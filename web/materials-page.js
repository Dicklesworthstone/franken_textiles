// State is local to this tab. Epoch/request checks cover worker responses AND delayed file reads.
import { buildMaterialStudyRequest, buildMaterialMotionRequest, buildMaterialScenarioRequest, buildMaterialScenarioMatrixRequest,
  buildMaterialStrainRequest, buildContactLoadsRequest,
  buildGuidedDesignAfterOperations, buildGuidedDesignRestartPoints, buildGuidedFitSpec, GUIDED_FIT_BODY_MEASUREMENTS,
  hasTextileWaterPolicy, hasTextileWaterMechanicsPolicy, buildMaterialSurfaceConditions,
  buildMaterialVaporSurfaceConditions, buildMaterialCoverageRequest, buildMaterialCoverageTopology,
  buildMaterialExteriorExchange, buildMicroclimateRequest, buildMicroclimateExteriorExchange,
  buildViscoLoweringRequest, buildRollCutOptions,
  buildWorkbenchStudyBundle, parseWorkbenchStudyBundle,
  MAX_WORKBENCH_STUDY_BYTES } from "./materials-study-builder.js";
import { buildMaterialScreenRequest } from "./materials-screen-builder.js";
import { BENCH_FIELDS, KIT_FIELDS, MAX_BENCH_OBSERVATION_BYTES, buildBenchKitRequest, openBenchObservations,
  buildBenchObservations, benchCutDraft, benchScaleReadings, benchStripPhoto, attachBenchPartner, detachBlankPartner } from "./materials-bench-builder.js";

const $ = id => document.getElementById(id);
const commands = [...document.querySelectorAll("[data-command]")];
const exchangeOps = ["heat", "vaporSurface", "coverage"];
const boundOperations = ["exports", "fold", ...exchangeOps, "cut", "stock", "stockIdentities", "stockPrice", "cutJob", "price", "sew", "sewPreview"];
const operations = [...boundOperations, "screen", "study", "scenario", "pressure", "linearizeOrigin", "treatment", "vapor", "calibrate",
  "stripAcquisition", "stripExperiment", "stripHistory", "cylinderExperiment", "stripFit", "cylinderFit", "benchKit", "benchCheckDesign", "benchIngest", "benchTrio", "outfit", "thermalSteady", "thermalPoint", "thermalHistory", "microclimate", "lowerVisco", "garmentcode", "bodyCheck"];
const selectionOperations = ["inspect", "pressure", "linearizeOrigin", "calibrate", "stripFit", "cylinderFit", "benchIngest"];
let worker, epoch = 0, sequence = 0, pending = null, ready = false;
let thermalInitial = null, steadyHistory = null, steadyReference = null;
let currentHistory = null, historyReference = null;
const steadyLayers = [];
let comparisonLayers = null;
let source = null, inspected = null, bound = null, drape = null;
let patternTransfer = null;
let preparedBy = null;
let pressureSource = null;
let originSource = null;
const originDomainFields = [["originWarpMin", "originWarpMax"], ["originWeftMin", "originWeftMax"], ["originShearMin", "originShearMax"]];
const originRationaleFields = ["originReference", "originAccessedOn", "originNote"];
const legJointFields = [
  ["LeftHip", "left_hip_deg", "left hip rotation in degrees"],
  ["LeftKnee", "left_knee_deg", "left knee rotation in degrees"],
  ["LeftAnkle", "left_ankle_deg", "left ankle rotation in degrees"],
  ["RightHip", "right_hip_deg", "right hip rotation in degrees"],
  ["RightKnee", "right_knee_deg", "right knee rotation in degrees"],
  ["RightAnkle", "right_ankle_deg", "right ankle rotation in degrees"],
];
let preparedTreatment = null;
let preparedImport = null, adoptedImport = false, selectedImportFit = null;
let sourceText = null, outfit = null;
let savedStudy = null, savedStudyRead = 0, studySavedFor = null;
let defaultChange = null;
let selectionRead = 0, patternRead = 0;
const sourceQuery = new URL(window.location.href).searchParams;
const studioLinen = "fs/il019-dusty-lotus-softened";
let openStudioExample = !sourceQuery.has("blank") && sourceQuery.get("sample") !== "blank" && ![...sourceQuery.keys()].some(key => /(?:Import|Return)$/.test(key));
let studioRevision = 0;
const traceImport = !sourceQuery.has("roundImport") && sourceQuery.has("traceImport");
let roundRead = 0, roundToken = sourceQuery.get(traceImport ? "traceImport" : "roundImport");
const roundFiles = new Map();
let roundReader = null;
let photoEvidence = null, photoTransfer = null, photoProblem = null;
let interfaceChange = null, interfaceRead = 0, interfaceReady = true;
let elasticChange = null, elasticTargetIds = [];
let calibratedPair = null;
let sewingPreviewSource = null;
let selectedStockRequest = null;
let benchObservationSource = null, benchObservationRead = 0;
let benchPhotoTransfer = null, benchPhotoReport = null;
let benchGeneratedTemplates = [];
const benchTrioFiles = { woven_linen: "benchLinen", bovine_leather: "benchLeather", performance_knit: "benchKnit" };
let benchTrioCandidates = null;
const pieceChanges = new Map(), urls = new Map();
const combinationGroups = new Map();
const studyCandidates = [];
const guidedScreenAttributes = [];
const screenProperties = {
  areal_density: "kg/m2", thickness: "m", width: "m", bulk_density: "kg/m3",
  thermal_resistance: "m2*K/W", thermal_conductivity: "W/(m*K)", specific_heat: "J/(kg*K)",
  vapor_resistance: "m2*Pa/W", warp_stiffness: "N/m", weft_stiffness: "N/m", shear_stiffness: "N/m",
  bending_rigidity: "N*m", friction_skin: "1", friction_self: "1",
};
const guidedDesignVariables = [];
const guidedDesignButtons = [];
const guidedDesignAfter = [], guidedDesignAfterButtons = [];
const guidedDesignRestarts = [], guidedDesignRestartButtons = [], guidedDesignRestartInputs = [];
const guidedFitPoints = [], guidedFitButtons = [];
let guidedFitText = null;
const guidedFitFields = ["Name", "Label", "Kind", "Instance", "From", "To", "Instances", "Line", "Vertex", "Landmark",
  "Dy", "Refs", "Scale", "Body", "BodyScale", "BodyOffset", "Minimum", "Nominal", "Maximum"];
let guidedDesignRestartNames = [];
let guidedDesignAfterSource = null, guidedDesignAfterProblem = "", guidedDesignAfterRead = 0;
let guidedDesignCurrent = 0;
let guidedDesignVertexSource = null, guidedDesignVertexProblem = "";
let guidedControlSource = null, guidedControlProblem = "";
let guidedDesignNomination = null;
const guidedDesignNominations = new Map();
let guidedScenarioCases = null, guidedScenarioCasesRead = 0;
let guidedDesignCaseNomination = null;
const guidedScenarioDrafts = [], guidedScenarioButtons = [];
const guidedMaterialStrainRegions = new Map(), guidedMaterialStrainRegionButtons = [];
const guidedContactRegions = new Map(), guidedContactRegionButtons = [];
const guidedRegionalObjectives = new Map(), guidedRegionalObjectiveButtons = [];
const guidedRegionalConstraints = new Map(), guidedRegionalConstraintButtons = [];
const guidedMotionKeyframes = [], guidedMotionButtons = [];
const guidedMotionWaterAmbientIntervals = new Map(), guidedMotionWaterAmbientButtons = [];
let waterAmbientBindRead = 0;
const guidedMotionHeatInitials = new Map(), guidedMotionHeatInitialButtons = [];
const guidedMotionHeatProfiles = new Map(), guidedMotionHeatProfileButtons = [];
const guidedMotionCoverageInitials = new Map(), guidedMotionCoverageInitialButtons = [];
const guidedMotionHeating = [["Plastic", "plastic_dissipation_heat"], ["Relaxation", "relaxation_dissipation_heat"],
  ["Bending", "bending_plastic_dissipation_heat"]];
const guidedMotionLiquidSources = [
  ["direct", "surface_water", "guidedMotionWaterFile", "the original textile-water policy"],
  ["alternatives", "surface_water_alternatives", "guidedMotionWaterAlternativesFile", "the original uncoupled water qualification collection"],
  ["paired", "coupled_water_alternatives", "guidedMotionWaterPairedFile", "the original paired water/mechanical qualification collection"],
];
const guidedCoverageLayers = new Map(), guidedCoverageInterfaces = new Map(), guidedCoverageButtons = [];
const guidedCoverageTopologyFields = ["guidedCoverageTriangles", "guidedCoverageDistance", "guidedCoverageCosine", "guidedCoverageSeparation", "guidedCoverageCells"];
const guidedCoverageBoundaryFields = ["guidedCoverageInside", "guidedCoverageOutside", "guidedCoverageInsideFilm", "guidedCoverageOutsideFilm"];
const guidedCoverageFields = [...guidedCoverageTopologyFields, ...guidedCoverageBoundaryFields];
const filmSuffixes = ["Inside", "Outside", "InsideFilm", "OutsideFilm"];
const exteriorSuffixes = ["Enabled", "Air", "Coefficient", "Min", "Max", "Reference", "Date", "Note", "Conditions",
  "Evidence", "AllowEstimates", "Radiation", "Radiant", "Property", "Face", "GrayConsent"];
const motionExteriorPrefixes = ["guidedMotionHeatExterior", "guidedMotionCoverageExterior", "guidedMotionExposedExterior"];
const microclimateFields = ["Temperature", "Pressure", "Humidity", "Correlation", "Length", "Wind", "Delta", "Gravity",
  "Exterior", "Min", "Max", "AllowEstimates"];
const viscoFields = ["E0", "EInf", "Alpha", "TauS", "FLoHz", "FHiHz", "NTerms", "RelTol",
  "ReplayEnabled", "ReplayDt", "ReplayStrains"];
const rollOptionFields = ["Copies", "Gap", "Edge", "End", "Allowance", "WidthBasis", "MaximumLength",
  "Nesting", "NestingPasses", "NestingWork", "Consolidate", "ConsolidationWork"];
const microclimateTargets = { heatExterior: "steady sheet heat", guidedCoverageExterior: "steady body/layer heat",
  guidedMotionHeatExterior: "moving sheet heat", guidedMotionCoverageExterior: "moving covered-cloth heat",
  guidedMotionExposedExterior: "moving exposed-cloth heat" };
let microclimateExterior = null, microclimateExteriorProblem = "";
const guidedCoverageDraftFields = ["guidedCoverageInstance", "guidedCoverageLayer", "guidedCoverageInner", "guidedCoverageOuter",
  "guidedCoverageResistance", "guidedCoverageBasis"];
let guidedScenarioDraftSource = {};
const guidedDesignFields = { key: "guidedDesignKey", kind: "guidedDesignKind", axis: "guidedDesignAxis",
  at: "guidedDesignAt", multiplier: "guidedDesignMultiplier", values: "guidedDesignValues", dx: "guidedDesignDx", dy: "guidedDesignDy",
  lower: "guidedDesignLower", upper: "guidedDesignUpper", initial: "guidedDesignInitial",
  initialStep: "guidedDesignInitialStep", minimumStep: "guidedDesignMinimumStep" };
const guidedMetrics = [
  ["guidedArea", "stock_area_m2", "roll"], ["guidedStockMass", "stock_mass_kg", "roll"], ["guidedMass", "assembly_mass_kg"],
  ["guidedCutTime", "cutting_modeled_path_seconds", "roll"], ["guidedSewTime", "sewing_modeled_production_seconds"],
  ["guidedMakespan", "sewing_parallel_makespan_seconds"], ["guidedScheduledFeed", "sewing_scheduled_feed_milliseconds"],
  ["guidedMaxTardiness", "sewing_maximum_tardiness_milliseconds"],
  ["guidedOrderCost", "selected_observed_order_cost", "roll"],
  ["guidedThreadLength", "thread_required_length_m"], ["guidedThreadCost", "thread_observed_order_cost"],
  ["guidedCombinedCost", "cut_and_sew_selected_order_cost", "priced"],
  ["guidedFiniteCount", "used_stock_count", "finite"], ["guidedFiniteArea", "used_stock_gross_area_m2", "finite"],
  ["guidedFiniteMass", "used_stock_mass_kg", "finite"], ["guidedFiniteTime", "finite_stock_modeled_path_seconds", "finite"],
  ["guidedJobArea", "cutting_job_stock_area_m2", "job"], ["guidedJobMass", "cutting_job_stock_mass_kg", "job"],
  ["guidedJobTime", "cutting_job_modeled_path_seconds", "job"], ["guidedJobCost", "cutting_job_selected_order_cost", "job"],
  ["guidedDrapeMass", "simulated_cloth_mass_kg"], ["guidedStrain", "max_absolute_edge_strain_pct"],
  ["guidedMotionStrain", "motion_max_absolute_edge_strain_pct"],
  ["guidedContactResultant", "body_contact_resultant_n"], ["guidedContactVertex", "max_body_contact_vertex_force_n"],
  ["guidedContactSum", "body_contact_sum_vertex_force_n"],
  ["guidedMotionContactResultant", "motion_peak_body_contact_resultant_n"],
  ["guidedMotionContactSum", "motion_peak_body_contact_sum_vertex_force_n"],
  ["guidedMotionContactVertex", "motion_max_body_contact_vertex_force_n"],
  ["guidedHeatPower", "independent_surface_power_w"],
];
// The lower extrema are raised, upper extrema lowered. Limits stay signed Green strain.
const guidedDirectionalMetrics = [
  ["guidedWarpMin", "min_warp_green_strain", "maximize", "minimum"],
  ["guidedWarpMax", "max_warp_green_strain", "minimize", "maximum"],
  ["guidedWeftMin", "min_weft_green_strain", "maximize", "minimum"],
  ["guidedWeftMax", "max_weft_green_strain", "minimize", "maximum"],
  ["guidedShearMin", "min_engineering_shear_green_strain", "maximize", "minimum"],
  ["guidedShearMax", "max_engineering_shear_green_strain", "minimize", "maximum"],
  ["guidedMotionWarpMin", "motion_min_warp_green_strain", "maximize", "minimum"],
  ["guidedMotionWarpMax", "motion_max_warp_green_strain", "minimize", "maximum"],
  ["guidedMotionWeftMin", "motion_min_weft_green_strain", "maximize", "minimum"],
  ["guidedMotionWeftMax", "motion_max_weft_green_strain", "minimize", "maximum"],
  ["guidedMotionShearMin", "motion_min_engineering_shear_green_strain", "maximize", "minimum"],
  ["guidedMotionShearMax", "motion_max_engineering_shear_green_strain", "minimize", "maximum"],
];
const guidedTransportMetrics = [
  ["guidedCoveragePower", "body_coverage_power_w"],
  ["guidedVaporSurfaceHeat", "independent_vapor_potential_heat_flow_w"],
  ["guidedVaporSurfaceMass", "independent_vapor_potential_mass_flow_kg_s"],
  ["guidedVaporCoverageHeat", "covered_vapor_potential_heat_flow_w"],
  ["guidedVaporCoverageMass", "covered_vapor_potential_mass_flow_kg_s"],
  ["guidedMotionVaporEnergy", "motion_covered_vapor_potential_energy_j"],
  ["guidedMotionVaporMass", "motion_covered_vapor_potential_mass_kg"],
  ["guidedBodyWaterEvaporated", "motion_wet_film_evaporated_mass_kg"],
  ["guidedBodyWaterRemaining", "motion_wet_film_remaining_liquid_mass_kg"],
  ["guidedBodyWaterUnmet", "motion_wet_film_unmet_demand_mass_kg"],
  ["guidedBodyWaterSupplied", "motion_wet_film_supplied_mass_kg"],
  ["guidedBodyWaterLatent", "motion_wet_film_body_reservoir_latent_energy_j"],
  ["guidedTextileWaterEvaporated", "textile_water_evaporated_mass_kg"],
  ["guidedTextileWaterRemaining", "textile_water_remaining_mass_kg"],
  ["guidedTextileWaterSupplied", "textile_water_supplied_mass_kg"],
  ["guidedTextileSupplyRequested", "textile_water_requested_supply_mass_kg"],
  ["guidedTextileSupplyUnmet", "textile_water_unmet_supply_mass_kg"],
  ["guidedTextileSupplyRemaining", "textile_water_remaining_supply_mass_kg"],
  ["guidedTextileWaterCondensed", "textile_water_condensed_mass_kg"],
  ["guidedTextileWaterDrained", "textile_water_drained_mass_kg"],
  ["guidedTextileWaterLatent", "textile_water_latent_energy_j"],
  ["guidedTextileWaterCondensationLatent", "textile_water_condensation_latent_energy_j"],
  ["guidedTextileVaporFinalPressure", "textile_water_final_vapor_pressure_pa"],
  ["guidedTextileVaporSampleMin", "textile_water_min_sample_vapor_pressure_pa"],
  ["guidedTextileVaporSampleMax", "textile_water_max_sample_vapor_pressure_pa"],
  ["guidedTextileVaporRemaining", "textile_water_remaining_vapor_mass_kg"],
  ["guidedTextileVaporHeatRemoved", "textile_water_isothermal_heat_removed_j"],
  ["guidedTextileAmbientInflow", "textile_water_ambient_vapor_inflow_mass_kg"],
  ["guidedTextileAmbientOutflow", "textile_water_ambient_vapor_outflow_mass_kg"],
  ["guidedTextileFinalMass", "textile_water_final_inertial_mass_kg"],
  ["guidedTextilePeakMass", "textile_water_max_sample_inertial_mass_kg"],
  ["guidedTextileMixingLoss", "textile_water_mixing_dissipation_j"],
  ["guidedTextileSeparationWork", "textile_water_outgoing_separation_work_j"],
  ["guidedTransientSurfaceInsideEnergy", "transient_surface_inside_energy_j"],
  ["guidedTransientSurfaceNetEnergy", "transient_surface_net_boundary_energy_j"],
  ["guidedTransientSurfaceSampleMin", "transient_surface_min_sample_temperature_c"],
  ["guidedTransientSurfaceSampleMax", "transient_surface_max_sample_temperature_c"],
  ["guidedTransientSurfaceFinalMin", "transient_surface_final_min_temperature_c"],
  ["guidedTransientSurfaceFinalMax", "transient_surface_final_max_temperature_c"],
  ["guidedTransientCoverageInsideEnergy", "transient_coverage_inside_energy_j"],
  ["guidedTransientCoverageNetEnergy", "transient_coverage_net_boundary_energy_j"],
  ["guidedTransientCoverageSampleMin", "transient_coverage_min_sample_temperature_c"],
  ["guidedTransientCoverageSampleMax", "transient_coverage_max_sample_temperature_c"],
  ["guidedTransientCoverageFinalMin", "transient_coverage_final_min_temperature_c"],
  ["guidedTransientCoverageFinalMax", "transient_coverage_final_max_temperature_c"],
];
const guidedTransportSources = [
  ["coverage", "guidedCoverage", "guidedCoverageFile", "the original scenario body/layer heat policy"],
  ["vaporSurface", "guidedVaporSurface", "guidedVaporSurfaceFile", "the original independent-sheet vapor conditions"],
  ["vaporCoverage", "guidedVaporCoverage", "guidedVaporCoverageFile", "the original scenario covered-body vapor policy"],
];
const sheetConditionForms = {
  heatConditions: { operation: "heat", build: buildMaterialSurfaceConditions, fields: [
    ["heatInside", "inside_c", "inside reservoir temperature"], ["heatOutside", "outside_c", "outside reservoir temperature"],
    ["heatInsideFilm", "inside_resistance_m2_k_w", "inside heat film resistance"], ["heatOutsideFilm", "outside_resistance_m2_k_w", "outside heat film resistance"],
  ] },
  vaporSurfaceConditions: { operation: "vaporSurface", build: buildMaterialVaporSurfaceConditions, fields: [
    ["vaporInside", "inside_vapor_pressure_pa", "inside vapor pressure"], ["vaporOutside", "outside_vapor_pressure_pa", "outside vapor pressure"],
    ["vaporInsideFilm", "inside_film_resistance_m2_pa_w", "inside vapor film resistance"], ["vaporOutsideFilm", "outside_film_resistance_m2_pa_w", "outside vapor film resistance"],
    ["vaporLatentHeat", "latent_heat_j_kg", "latent heat"],
  ] },
};
const guidedRequired = [
  ["guidedRequireCutting", "cutting", "roll"], ["guidedRequireCutProgram", "cutting_program", "roll"],
  ["guidedRequireSewing", "sewing"], ["guidedRequirePurchasing", "purchasing", "roll"],
  ["guidedRequireThread", "sewing_consumables"], ["guidedRequireThreadPurchasing", "sewing_purchasing"],
  ["guidedRequireCombined", "cut_and_sew_purchasing", "priced"], ["guidedRequireMass", "assembly_mass"],
  ["guidedRequireFinite", "finite_stock", "finite"], ["guidedRequireFiniteProgram", "finite_stock_program", "finite"],
  ["guidedRequireJob", "cutting_job", "job"], ["guidedRequireJobProgram", "cutting_job_program", "job"],
  ["guidedRequireJobPurchasing", "cutting_job_purchasing", "job"],
  ["guidedRequireDrape", "drape"], ["guidedRequireSurface", "surface"],
  ["guidedRequireMaterialStrain", "material_strain"], ["guidedRequireMotion", "motion"],
  ["guidedRequireMotionMaterialStrain", "motion_material_strain"],
  ["guidedRequireContactLoads", "contact_loads"], ["guidedRequireMotionContactLoads", "motion_contact_loads"],
  ["guidedRequireCoverage", "coverage"], ["guidedRequireVaporSurface", "vapor_surface"],
  ["guidedRequireVaporCoverage", "vapor_coverage"], ["guidedRequireMotionVaporCoverage", "motion_vapor_coverage"],
  ["guidedRequireBodyWater", "motion_wet_film"],
  ["guidedRequireTransientSurface", "transient_surface"],
  ["guidedRequireTransientCoverage", "transient_coverage"],
];
let studyCandidateSequence = 0;
const outfitTargets = new Map();
const sections = new Map();
const linkedResults = ["benchKit", "benchCheckDesign", "benchIngest", "pressure", "thermalSteady", "thermalPoint", "thermalHistory", "sew", "sewPreview", ...exchangeOps];
for (const op of operations) {
  const section = document.createElement("div"); section.hidden = true;
  const title = document.createElement("h3"); title.textContent = ({ screen: "Source-qualified screening",
    study: "Fixed-pattern manufacturing alternatives", scenario: "Fresh drape and heat alternatives",
    pressure: "Pressure-conditioned material", linearizeOrigin: "Bounded origin membrane approximation",
    treatment: "Laundering and dimensional treatment", vapor: "Potential evaporative transfer", calibrate: "Identified material behavior",
    thermalSteady: "Steady heat flow through the sample",
    heat: "Independent sheet heat", coverage: "Layered body coverage",
    thermalPoint: "Material at the stated temperature", thermalHistory: "Dry heating and cooling history",
    microclimate: "Microclimate air, convection and radiosity", lowerVisco: "Fractional viscoelastic Prony lowering",
    stripAcquisition: "Complete clamped-strip acquisitions", stripExperiment: "Clamped-strip experiment",
    stripHistory: "Strip loading and recovery", cylinderExperiment: "Cylindrical-holder forward experiment", vaporSurface: "Vapor transfer on this drape",
    stripFit: "Clamped-strip identification", cylinderFit: "Cylindrical-holder identification",
    benchKit: "Bench characterization worksheet & SVG checklist", benchCheckDesign: "Fisher-information D-optimal excitation check",
    benchTrio: "Three bench materials on the original pattern",
    benchIngest: "Ingested bench material characterization", outfit: "Imported joint outfit", cutJob: "Complete mixed cutting job",
    stockIdentities: "Exact physical-stock identities", stockPrice: "Whole-item finite-stock prices",
    sew: "Sewing plan", sewPreview: "Sewing operation preview",
    garmentcode: "Imported GarmentCode pattern — review required", bodyCheck: "Body target comparison" })[op] || op;
  const summary = document.createElement("pre"), links = document.createElement("div"); links.className = "links";
  const comparison = document.createElement("div"); comparison.className = "comparison";
  if (op === "thermalSteady" || op === "thermalHistory") {
    const metadata = document.createElement("details"), heading = document.createElement("summary");
    heading.textContent = op === "thermalSteady" ? "Model limits and request identity" : "Model limits, boundaries and time settings";
    summary.className = "thermal-summary";
    metadata.append(heading, summary);
    section.append(title, comparison, metadata, links);
  } else section.append(title, summary, comparison, links);
  if (linkedResults.includes(op)) {
    section.id = op + "Result";
    const back = document.createElement("a"); back.href = op === "thermalSteady" ? "#steadySource" : op === "pressure" ? "#compressionRequest" : "#" + op;
    back.textContent = exchangeOps.includes(op) ? "Back to drape exchange controls" :
      op === "pressure" ? "Back to compression controls" :
      op === "thermalSteady" ? "Back to steady heat controls" :
      op.startsWith("thermal") ? "Back to temperature controls" :
      op.startsWith("sew") ? "Back to sewing controls" : "Back to bench controls";
    section.append(back);
  }
  $("outputs").append(section);
  sections.set(op, { section, summary, comparison, links, study: null, adoptions: [] });
}
const text = value => JSON.stringify(value, null, 2);
const fitMode = () => $("fitSource").value || "file";
const has = id => id === "fit" && fitMode() !== "file" ? fitMode() === "guided" && guidedFitText !== null :
  (id === "stockRequest" && selectedStockRequest !== null) || roundFiles.has(id) || !!$(id).files.length;
const benchTrioMode = () => $("studyMode").value === "trio";
const guidedStudyMode = () => $("studyMode").value === "guided" || benchTrioMode();
const linkedDesignActive = () => $("studyMode").value === "guided" && $("guidedDesign").checked;
const guidedScreenMode = () => $("screenMode").value === "guided";
const guidedScenarioMode = () => ["guided", "guided_matrix"].includes($("scenarioMode").value);
const guidedMatrixMode = () => $("scenarioMode").value === "guided_matrix";
const guidedMotionMode = () => $("guidedScenarioMotion").checked ? ($("guidedMotionSource").value || "form") : "none";
const sheetConditionsMode = id => $(id + "Source").value || "file";
const guidedVaporSurfaceMode = () => $("guidedVaporSurfaceSource").value || "file";
const guidedCoverageMode = () => $("guidedCoverageSource").value || "file";
const guidedMotionCoverageActive = () => guidedMotionMode() === "form" && $("guidedMotionCoverage").checked;
const guidedCoverageTopologyActive = () => ($("guidedCoverage").checked && guidedCoverageMode() === "form") || guidedMotionCoverageActive();
const guidedStockMode = () => $("guidedStockMode").value || "roll";
const guidedStockScope = (scope, mode) => !scope || scope === mode || (scope === "priced" && ["roll", "job"].includes(mode));
const studyUsesBody = () => guidedStudyMode() ? linkedDesignActive() : $("studyOnBody").checked;
const studyBodyMode = () => $("studyBodySource").value || "measurements";
function studyBodyReady() {
  const mode = studyBodyMode();
  if (mode === "accepted") return has("bodyFitFile") && $("bodyFitConsent").checked;
  if (mode === "request") return has("scenarioBody");
  return ["measurements", "preview"].includes(mode) && has("measurements");
}
function bodyDependentStudies(id) {
  const mode = studyBodyMode();
  const used = id === "body" || (id === "scenarioBody" && mode === "request") ||
    (id === "measurements" && ["measurements", "accepted", "preview"].includes(mode)) ||
    (["bodyArmDeg", "drapeIndependentArms", "drapeArmLeft", "drapeArmRight", "drapeLegs", "drapeLegFraction", "drapeHipDeg", "drapeSkinning", "drapeHands", "drapeFeet", "drapeHandPose", "drapeThumbPose"].includes(id) && ["preview", "accepted"].includes(mode)) ||
    (["bodyFitFile", "bodyFitConsent"].includes(id) && mode === "accepted");
  return used ? ["scenario", ...(studyUsesBody() || (id === "body" && savedStudy?.request.onBody) ? ["study"] : [])] : [];
}
function guidedSourceStudies(id) {
  const scenarioSource = guidedScenarioMode() &&
    ((id === "fit" && $("guidedScenarioFitSource").value === "file") ||
      (id === "heatConditions" && $("guidedScenarioHeat").checked) ||
      (id === "vaporSurfaceConditions" && $("guidedVaporSurface").checked && guidedVaporSurfaceMode() === "workbench"));
  const scenarioKeys = scenarioSource ? [guidedMatrixMode() ? "scenarioDraft" : "scenario"] : [];
  if (!guidedStudyMode()) return scenarioKeys;
  const mode = guidedStockMode(), cutting = $("guidedCutting").checked;
  const used = (id === "fit" && linkedDesignActive()) ||
    (id === "cutOptions" && cutting && mode === "roll" && $("guidedCuttingSource").value === "file") ||
    (id === "stockRequest" && cutting && mode === "finite") || (id === "cutJobRequest" && cutting && mode === "job") ||
    (["sewOptions", "sewOptimize"].includes(id) && $("guidedSewing").checked) ||
    (["quotes", "market"].includes(id) && mode === "roll" && $("guidedPurchasing").checked);
  return used ? ["study", "scenario", ...scenarioKeys] : scenarioKeys;
}
function controls() {
  if (pending && pending.op !== "fold") showFoldCrossing();
  $("loadMaterialExample").disabled = !ready || !!pending;
  for (const id of ["timeMaxHalvings", "timeMaxTrials"]) $(id).disabled = !$("splitTimeSteps").checked;
  for (const id of ["drapeStepS", "drapeSewSteps", "drapeDrapeSteps", "drapeNewtonTol"]) $(id).disabled = !$("customDrapeSchedule").checked;
  for (const id of ["staticTolMm", "staticMaxNewton"]) $(id).disabled = !$("staticEquilibrium").checked;
  $("drapeRhoInf").disabled = $("drapeIntegrator").value !== "generalized_alpha";
  $("drapeNedoIterations").disabled = !["nedo", "nedo_fixed"].includes($("drapeNewtonStrategy").value);
  for (const [toggle, ids] of [
    ["drapeAirDrag", ["drapeAirWindX", "drapeAirWindY", "drapeAirWindZ"]],
    ["drapeStickSlip", ["drapeStickSlipMus", "drapeStickSlipMuk", "drapeStickSlipV"]],
    ["drapeSelfStickSlip", ["drapeSelfStickSlipMus", "drapeSelfStickSlipMuk", "drapeSelfStickSlipV"]],
    ["drapeAdaptiveMesh", ["drapeMeshMinMm", "drapeMeshCvt", "drapeMeshTurnRad", "drapeMeshGather"]],
    ["drapeConstruction", ["drapeHemWidthMm", "drapeHemMassMult", "drapeHemBendMult", "drapeSeamWidthMm", "drapeSeamMassMult", "drapeSeamBendMult"]],
    ["drapeStartRepulsion", ["drapeRepulsionMm", "drapeRepulsionStiffness", "drapeRepulsionPeriod", "drapeRepulsionMaxChecks"]],
  ]) {
    for (const id of ids) $(id).disabled = !$(toggle).checked;
  }
  const guided = guidedStudyMode();
  const authoredFit = fitMode() === "guided", fitKind = $("guidedFitKind").value || "vertical";
  $("guidedFit").hidden = !authoredFit; $("fitFileField").hidden = authoredFit;
  $("importFitNote").hidden = authoredFit || selectedImportFit === null;
  $("importFitFiles").hidden = authoredFit;
  $("guidedFitInstanceField").hidden = !["width", "vertical"].includes(fitKind);
  $("guidedFitVerticalFields").hidden = fitKind !== "vertical";
  $("guidedFitInstancesField").hidden = fitKind !== "girth";
  $("guidedFitLineField").hidden = fitKind !== "width";
  $("guidedFitVertexField").hidden = fitKind !== "width" || $("guidedFitLine").value === "landmark";
  $("guidedFitLandmarkField").hidden = fitKind !== "girth" && !(fitKind === "width" && $("guidedFitLine").value === "landmark");
  $("guidedFitDyField").hidden = !["width", "girth"].includes(fitKind);
  $("guidedFitPathFields").hidden = fitKind !== "path";
  $("guidedFitAdd").disabled = !source || !authoredFit || guidedFitPoints.length >= 32;
  $("guidedFitClear").disabled = !guidedFitPoints.length;
  for (const button of guidedFitButtons) button.disabled = !source || !authoredFit;
  for (const el of commands) el.disabled = !ready || !!pending;
  $("loadedInsulation").disabled = $("search").disabled;
  for (const section of sections.values()) {
    for (const button of section.adoptions) button.disabled = !ready || !!pending ||
      (typeof button.screenSelection === "string" && (!source || studyCandidates.length >= 7 || hasStudySelection(button.screenSelection)));
  }
  $("guidedScreen").hidden = !guidedScreenMode(); $("screenFileControls").hidden = guidedScreenMode();
  const customScreenProperty = $("guidedScreenProperty").value === "custom";
  $("guidedScreenCustom").hidden = !customScreenProperty;
  $("guidedScreenUnit").disabled = !customScreenProperty;
  if (!customScreenProperty) $("guidedScreenUnit").value = screenProperties[$("guidedScreenProperty").value] || "";
  $("addScreenAttribute").disabled = guidedScreenAttributes.length >= 64;
  $("clearScreenAttributes").disabled = !guidedScreenAttributes.length;
  $("bind").disabled ||= !source || !interfaceReady;
  $("openPatternWorkbench").disabled = !ready || !!pending || !bound;
  $("sew").textContent = $("sewPlanOnly").checked ?
    ($("sewOptimize").checked ? "Choose recipes & plan operations" : "Plan sewing operations") :
    ($("sewOptimize").checked ? "Choose recipes & evaluate stitch paths" : "Evaluate sewing & stitch paths");
  $("assign").disabled = !!pending || !source || !inspected;
  $("elasticTargets").disabled ||= !source;
  $("elasticInstances").disabled = !!pending || !source || !elasticTargetIds.length;
  $("stageElastic").disabled ||= !source || !inspected || !interfaceReady || !$("elasticInstances").selectedOptions.length;
  $("clearElastic").disabled = !!pending || elasticChange === null;
  $("reset").disabled = !!pending || !source;
  $("addCombination").disabled = !!pending || !source || !inspected;
  $("clearCombinations").disabled = !!pending || !combinationGroups.size;
  $("addStudyCandidate").disabled = !ready || !!pending || !source || !inspected || studyCandidates.length >= 7;
  $("addStudyConfiguration").disabled = !ready || !!pending || !source || !interfaceReady || studyCandidates.length >= 7 ||
    (defaultChange === null && !pieceChanges.size && interfaceChange === null && elasticChange === null);
  $("clearStudyCandidates").disabled = !studyCandidates.length;
  $("guidedStudy").hidden = !guided;
  $("studyFileControls").hidden = guided;
  $("shortlistControls").hidden = benchTrioMode();
  $("benchTrioControls").hidden = !benchTrioMode();
  const namedPieces = $("benchTrioTarget").value === "pieces";
  $("benchTrioPieces").disabled = !source || !namedPieces;
  $("clearBenchTrioInterfaces").disabled = !has("benchTrioInterfaces");
  $("benchTrio").disabled ||= !benchTrioMode() || !source || !Object.values(benchTrioFiles).every(has) ||
    (namedPieces && !$("benchTrioPieces").selectedOptions.length);
  $("guidedScenario").hidden = !guidedScenarioMode();
  $("scenarioFileControls").hidden = guidedScenarioMode();
  for (const id of ["guidedScenarioSubdivisionHalvings", "guidedScenarioSubdivisionTrials"]) {
    $(id).disabled = !guidedScenarioMode() || !$("guidedScenarioSubdivision").checked;
  }
  $("guidedScenarioRhoInf").disabled = !guidedScenarioMode() || $("guidedScenarioIntegrator").value !== "generalized_alpha";
  $("guidedScenarioNedoIterations").disabled = !guidedScenarioMode() || !["nedo", "nedo_fixed"].includes($("guidedScenarioNewtonStrategy").value);
  for (const id of ["guidedScenarioStaticTolMm", "guidedScenarioStaticMaxNewton"]) {
    $(id).disabled = !guidedScenarioMode() || !$("guidedScenarioStaticEquilibrium").checked;
  }
  for (const [toggle, ids] of [
    ["guidedScenarioAirDrag", ["guidedScenarioAirWindX", "guidedScenarioAirWindY", "guidedScenarioAirWindZ"]],
    ["guidedScenarioStickSlip", ["guidedScenarioStickSlipMus", "guidedScenarioStickSlipMuk", "guidedScenarioStickSlipV"]],
    ["guidedScenarioSelfStickSlip", ["guidedScenarioSelfStickSlipMus", "guidedScenarioSelfStickSlipMuk", "guidedScenarioSelfStickSlipV"]],
    ["guidedScenarioAdaptiveMesh", ["guidedScenarioMeshMinMm", "guidedScenarioMeshCvt", "guidedScenarioMeshTurnRad", "guidedScenarioMeshGather"]],
    ["guidedScenarioConstruction", ["guidedScenarioHemWidthMm", "guidedScenarioHemMassMult", "guidedScenarioHemBendMult", "guidedScenarioSeamWidthMm", "guidedScenarioSeamMassMult", "guidedScenarioSeamBendMult"]],
    ["guidedScenarioStartRepulsion", ["guidedScenarioRepulsionMm", "guidedScenarioRepulsionStiffness", "guidedScenarioRepulsionPeriod", "guidedScenarioRepulsionMaxChecks"]],
  ]) {
    for (const id of ids) $(id).disabled = !guidedScenarioMode() || !$(toggle).checked;
  }
  $("guidedScenarioMatrix").hidden = !guidedMatrixMode();
  $("guidedScenarioCasePolicy").hidden = !guidedMatrixMode();
  $("guidedScenarioComparison").disabled = !guidedMatrixMode() || $("guidedScenarioPolicySource").value !== "file";
  $("addScenarioCase").disabled = !ready || !!pending || !source || !guidedMatrixMode() || guidedScenarioDrafts.length >= 8;
  $("clearScenarioCases").disabled = !guidedScenarioDrafts.length;
  for (const { button, unavailable, replace } of guidedScenarioButtons) button.disabled = unavailable || (replace && (!ready || !!pending));
  const motion = $("guidedScenarioMotion").checked, motionMode = guidedMotionMode();
  $("guidedMotionControls").hidden = !motion;
  const legMode = $("guidedMotionLegs").value;
  $("guidedMotionLegFraction").disabled = !["seated", "squat"].includes(legMode);
  for (const [suffix] of legJointFields) {
    $("guidedMotionLeg" + suffix).disabled = motionMode !== "form" || legMode !== "joints";
  }
  const motionWind = motionMode === "form" && $("guidedMotionWind").checked;
  $("guidedMotionWind").disabled = !source || !guidedScenarioMode() || motionMode !== "form";
  $("guidedMotionWindFields").hidden = !motionWind;
  for (const axis of ["X", "Y", "Z"]) $("guidedMotionWind" + axis).disabled = !source || !guidedScenarioMode() || !motionWind;
  for (const side of ["Left", "Right"]) {
    $("guidedMotionArm" + side).disabled = motionMode !== "form" || !$("guidedMotionIndependentArms").checked;
    $("guidedMotionElbow" + side).disabled = motionMode !== "form" || !$("guidedMotionElbows").checked;
  }
  for (const axis of ["X", "Y", "Z"]) {
    $("guidedMotionRoot" + axis).disabled = motionMode !== "form" || !$("guidedMotionTranslate").checked;
    $("guidedMotionRotation" + axis).disabled = motionMode !== "form" || !$("guidedMotionRotate").checked;
  }
  $("addMotionKeyframe").disabled = !source || !guidedScenarioMode() || motionMode !== "form" || guidedMotionKeyframes.length >= 16;
  $("clearMotionKeyframes").disabled = motionMode !== "form" || !guidedMotionKeyframes.length;
  for (const button of guidedMotionButtons) button.disabled = !source || !guidedScenarioMode() || motionMode !== "form";
  $("addScenarioCase").disabled ||= motionMode === "form" && !guidedMotionKeyframes.length;
  $("guidedScenarioGoals").hidden = !guided;
  for (const id of ["guidedRegionalObjectiveMetric", "guidedRegionalObjectiveName", "guidedRegionalObjectiveDirection", "saveRegionalObjective",
    "guidedRegionalMetric", "guidedRegionalName", "guidedRegionalMinimum", "guidedRegionalMaximum", "saveRegionalConstraint"]) {
    $(id).disabled = !source || !guided;
  }
  $("clearRegionalObjectives").disabled = !source || !guided || !guidedRegionalObjectives.size;
  for (const button of guidedRegionalObjectiveButtons) button.disabled = !source || !guided;
  $("clearRegionalConstraints").disabled = !source || !guided || !guidedRegionalConstraints.size;
  for (const button of guidedRegionalConstraintButtons) button.disabled = !source || !guided;
  $("guidedMaterialStrainControls").hidden = !$("guidedMaterialStrain").checked;
  $("guidedMaterialStrainInstances").disabled = !$("guidedMaterialStrain").checked || $("guidedMaterialStrainScope").value !== "instances";
  const strainRegions = $("guidedMaterialStrain").checked && $("guidedMaterialStrainScope").value === "regions";
  $("guidedMaterialStrainRegionControls").hidden = !strainRegions;
  for (const id of ["guidedMaterialStrainRegionName", "guidedMaterialStrainRegionInstance", "guidedMaterialStrainRegionPolygon",
    "saveMaterialStrainRegion"]) $(id).disabled = !source || !guidedScenarioMode() || !strainRegions;
  $("clearMaterialStrainRegions").disabled = !source || !guidedScenarioMode() || !strainRegions || !guidedMaterialStrainRegions.size;
  for (const button of guidedMaterialStrainRegionButtons) button.disabled = !source || !guidedScenarioMode() || !strainRegions;
  const contactLoads = $("guidedContactLoads").checked;
  $("guidedContactLoadsControls").hidden = !contactLoads;
  for (const id of ["guidedContactLoadsScope", "guidedContactVertexBudget", "guidedContactPairBudget"]) $(id).disabled = !contactLoads;
  $("guidedContactLoadsInstances").disabled = !contactLoads || $("guidedContactLoadsScope").value !== "instances";
  const contactRegions = contactLoads && $("guidedContactLoadsScope").value === "regions";
  $("guidedContactRegionControls").hidden = !contactRegions;
  for (const id of ["guidedContactRegionName", "guidedContactRegionInstance", "guidedContactRegionPolygon",
    "saveContactRegion"]) $(id).disabled = !source || !guidedScenarioMode() || !contactRegions;
  $("clearContactRegions").disabled = !source || !guidedScenarioMode() || !contactRegions || !guidedContactRegions.size;
  for (const button of guidedContactRegionButtons) button.disabled = !source || !guidedScenarioMode() || !contactRegions;
  for (const [, id, file] of guidedTransportSources) $(file).disabled = !$(id).checked;
  const coverageForm = guidedCoverageMode() === "form", steadyCoverageForm = $("guidedCoverage").checked && coverageForm;
  const editCoverage = !!source && guidedScenarioMode() && guidedCoverageTopologyActive();
  $("guidedCoverageSource").disabled = !$("guidedCoverage").checked;
  $("guidedCoverageFileField").hidden = coverageForm; $("guidedCoverageFile").disabled ||= coverageForm;
  $("guidedCoverageForm").hidden = !guidedCoverageTopologyActive();
  $("guidedCoverageSteadyConditions").hidden = !steadyCoverageForm;
  $("guidedCoverageMotionUse").hidden = !guidedMotionCoverageActive();
  for (const id of [...guidedCoverageTopologyFields, ...guidedCoverageDraftFields, "saveCoverageLayer", "saveCoverageInterface"]) $(id).disabled = !editCoverage;
  for (const id of guidedCoverageBoundaryFields) $(id).disabled = !source || !guidedScenarioMode() || !steadyCoverageForm;
  $("clearCoverageTopology").disabled = !editCoverage || !(guidedCoverageLayers.size || guidedCoverageInterfaces.size);
  for (const button of guidedCoverageButtons) button.disabled = !editCoverage;
  $("guidedVaporSurfaceSource").disabled = !$("guidedVaporSurface").checked;
  $("guidedVaporSurfaceFileField").hidden = guidedVaporSurfaceMode() !== "file";
  $("guidedVaporSurfaceFile").disabled ||= guidedVaporSurfaceMode() !== "file";
  $("guidedMotionForm").hidden = motionMode !== "form";
  $("guidedMotionFileField").hidden = motionMode !== "file";
  const carry = motionMode === "form" && $("guidedMotionCarry").checked;
  $("guidedMotionCarry").disabled = !source || !guidedScenarioMode() || motionMode !== "form";
  $("guidedMotionCarryControls").hidden = !carry;
  $("guidedMotionCarryRadiusMm").disabled = !source || !guidedScenarioMode() || !carry;
  const poseSampling = motionMode === "form" && $("guidedMotionPoseSampling").checked;
  $("guidedMotionPoseSampling").disabled = !source || !guidedScenarioMode() || motionMode !== "form";
  $("guidedMotionPoseSamplingControls").hidden = !poseSampling;
  for (const id of ["guidedMotionPoseStep", "guidedMotionPoseSegments"]) {
    $(id).disabled = !source || !guidedScenarioMode() || !poseSampling;
  }
  for (const [domain, initials, buttons] of [["Heat", guidedMotionHeatInitials, guidedMotionHeatInitialButtons],
    ["Coverage", guidedMotionCoverageInitials, guidedMotionCoverageInitialButtons]]) {
    const prefix = `guidedMotion${domain}`, enabled = motionMode === "form" && $(prefix).checked;
    $(prefix + "Settings").hidden = !enabled; $(prefix + "Boundary").hidden = !enabled;
    for (const suffix of ["Initial", "Step", "Budget", ...(domain === "Heat" ? ["Cells"] : ["GeometryBudget"]),
      "Inside", "Outside", "InsideFilm", "OutsideFilm", ...guidedMotionHeating.map(([suffix]) => suffix)]) $(prefix + suffix).disabled = !enabled;
    const profiles = domain === "Heat" && $("guidedMotionHeatInitialMode").value === "profiles";
    if (domain === "Heat") {
      $("guidedMotionHeatInitialMode").disabled = !source || !guidedScenarioMode() || !enabled;
      $("guidedMotionHeatDefaultField").hidden = profiles;
      $("guidedMotionHeatUniform").hidden = profiles;
      $("guidedMotionHeatProfileSettings").hidden = !profiles;
      $("guidedMotionHeatInitial").disabled ||= profiles;
      const editProfiles = !!source && guidedScenarioMode() && enabled && profiles;
      for (const id of ["guidedMotionHeatProfileInstance", "guidedMotionHeatProfileValues", "addMotionHeatProfile"]) $(id).disabled = !editProfiles;
      $("clearMotionHeatProfiles").disabled = !editProfiles || !guidedMotionHeatProfiles.size;
      for (const button of guidedMotionHeatProfileButtons) button.disabled = !editProfiles;
    }
    const editInitials = !!source && guidedScenarioMode() && enabled && !profiles;
    for (const id of [prefix + "Instance", prefix + "InstanceInitial", `addMotion${domain}Instance`]) $(id).disabled = !editInitials;
    $(`clearMotion${domain}Instances`).disabled = !editInitials || !initials.size;
    for (const button of buttons) button.disabled = !editInitials;
  }
  const editLiquid = !!source && guidedScenarioMode() && motionMode === "form" && $("guidedMotionHeat").checked;
  const editCompression = !!source && guidedScenarioMode() && motionMode === "form" &&
    ($("guidedMotionHeat").checked || $("guidedMotionCoverage").checked);
  $("guidedMotionCompression").disabled = !editCompression;
  $("guidedMotionCompressionFileField").hidden = !$("guidedMotionCompression").checked;
  $("guidedMotionCompressionTargetField").hidden = !$("guidedMotionCompression").checked;
  $("guidedMotionCompressionTarget").disabled = !editCompression || !$("guidedMotionCompression").checked;
  $("guidedMotionCompressionFile").disabled = !editCompression || !$("guidedMotionCompression").checked;
  const liquidMode = $("guidedMotionWaterMode").value || "none";
  $("guidedMotionWaterMode").disabled = !editLiquid;
  for (const [mode, , file] of guidedMotionLiquidSources) {
    $(file + "Field").hidden = liquidMode !== mode;
    $(file).disabled = !editLiquid || liquidMode !== mode;
  }
  const directLiquid = liquidMode === "direct";
  $("guidedMotionWaterMechanicalField").hidden = !directLiquid;
  $("guidedMotionWaterMechanical").disabled = !editLiquid || !directLiquid;
  const directMechanics = directLiquid && $("guidedMotionWaterMechanical").checked;
  $("guidedMotionWaterMechanicsFileField").hidden = !directMechanics;
  $("guidedMotionWaterMechanicsFile").disabled = !editLiquid || !directMechanics;
  $("guidedMotionWaterSupplyField").hidden = !directLiquid;
  $("guidedMotionWaterSupply").disabled = !editLiquid || !directLiquid;
  const directSupply = directLiquid && $("guidedMotionWaterSupply").checked;
  $("guidedMotionWaterSupplyFileField").hidden = !directSupply;
  $("guidedMotionWaterSupplyFile").disabled = !editLiquid || !directSupply;
  $("guidedMotionWaterDonorField").hidden = !directLiquid;
  $("guidedMotionWaterDonor").disabled = !editLiquid || !directLiquid;
  const directDonor = directLiquid && $("guidedMotionWaterDonor").checked;
  $("guidedMotionWaterDonorFileField").hidden = !directDonor;
  $("guidedMotionWaterDonorFile").disabled = !editLiquid || !directDonor;
  const ambientMode = $("guidedMotionWaterAmbientMode").value || "none";
  $("guidedMotionWaterAmbientModeField").hidden = !directLiquid;
  $("guidedMotionWaterAmbientMode").disabled = !editLiquid || !directLiquid;
  const directAmbientConstant = directLiquid && ambientMode === "constant";
  $("guidedMotionWaterAmbientFileField").hidden = !directAmbientConstant;
  $("guidedMotionWaterAmbientFile").disabled = !editLiquid || !directAmbientConstant;
  const directAmbientIntervals = directLiquid && ambientMode === "intervals";
  $("guidedMotionWaterAmbientIntervalsBox").hidden = !directAmbientIntervals;
  const editAmbientIntervals = editLiquid && directAmbientIntervals;
  $("guidedMotionWaterAmbientInterval").disabled = !editAmbientIntervals || !guidedMotionKeyframes.length;
  $("guidedMotionWaterAmbientIntervalFile").disabled = !editAmbientIntervals || !guidedMotionKeyframes.length;
  $("saveMotionWaterAmbientInterval").disabled = !editAmbientIntervals || !guidedMotionKeyframes.length;
  $("clearMotionWaterAmbientIntervals").disabled = !editAmbientIntervals || !guidedMotionWaterAmbientIntervals.size;
  for (const button of guidedMotionWaterAmbientButtons) button.disabled = !editAmbientIntervals;
  const exposedFilms = guidedMotionCoverageActive() && $("guidedMotionExposedMode").value === "films";
  $("guidedMotionExposedMode").disabled = !guidedMotionCoverageActive(); $("guidedMotionExposedFilms").hidden = !exposedFilms;
  for (const suffix of ["Inside", "Outside", "InsideFilm", "OutsideFilm"]) $("guidedMotionExposed" + suffix).disabled = !exposedFilms;
  $("studyTarget").disabled = !source || (studyCandidates.length > 0 && !studyNeedsTarget());
  $("studyPieces").disabled = $("studyTarget").disabled || $("studyTarget").value !== "pieces";
  $("guidedDesign").disabled = !source;
  $("guidedDesignControls").hidden = !$("guidedDesign").checked;
  for (const id of ["guidedDesignPieces", "guidedDesignVertices", "guidedDesignCurveControls", ...Object.values(guidedDesignFields), "guidedDesignMax", "guidedDesignGridBudget",
    "guidedDesignMode", "guidedDesignJoint", "guidedDesignInterpolate", "guidedDesignConstraintInterpolate", "guidedDesignObjective", "guidedDesignRestore", "guidedDesignMaterial", "guidedDesignMultiple", "guidedDesignMaterials", "guidedDesignCase", "guidedDesignEvaluations"]) {
    $(id).disabled = !source || !$("guidedDesign").checked;
  }
  const adaptiveDesign = $("guidedDesignMode").value === "adaptive";
  $("guidedDesignGridDomain").hidden = adaptiveDesign; $("guidedDesignAdaptiveDomain").hidden = !adaptiveDesign;
  $("guidedDesignGridBudgetField").hidden = adaptiveDesign; $("guidedDesignGridNote").hidden = adaptiveDesign;
  $("guidedDesignAdaptivePolicy").hidden = !adaptiveDesign;
  $("guidedDesignRestartControls").hidden = !adaptiveDesign;
  const restartActive = !!source && guided && $("guidedDesign").checked && adaptiveDesign;
  $("guidedDesignDomainRestarts").disabled = !restartActive;
  for (const { input } of guidedDesignRestartInputs) input.disabled = !restartActive;
  $("guidedDesignRestartAdd").disabled = !restartActive || guidedDesignRestarts.length >= 31;
  $("guidedDesignRestartClear").disabled = !restartActive || !guidedDesignRestarts.length;
  for (const { button, unavailable } of guidedDesignRestartButtons) button.disabled = !restartActive || unavailable;
  for (const id of ["guidedDesignValues", "guidedDesignGridBudget"]) $(id).disabled ||= adaptiveDesign;
  for (const id of ["guidedDesignLower", "guidedDesignUpper", "guidedDesignInitial", "guidedDesignInitialStep", "guidedDesignMinimumStep",
    "guidedDesignJoint", "guidedDesignInterpolate", "guidedDesignConstraintInterpolate", "guidedDesignObjective", "guidedDesignRestore", "guidedDesignMaterial", "guidedDesignMultiple", "guidedDesignMaterials", "guidedDesignCase", "guidedDesignEvaluations"]) $(id).disabled ||= !adaptiveDesign;
  const objective = $("guidedDesignObjective").value;
  const consumerDesign = ["consumer_comparison", "consumer_pareto", "consumer_worst_case", "consumer_matrix_pareto"].includes(objective);
  $("guidedDesignRestoreField").hidden = !adaptiveDesign;
  $("guidedDesignConstraintInterpolateField").hidden = !adaptiveDesign || !consumerDesign;
  $("guidedDesignConstraintInterpolate").disabled ||= !consumerDesign || !$("guidedDesignRestore").checked;
  const materialPareto = ["consumer_pareto", "consumer_matrix_pareto"].includes(objective);
  const severalMaterials = materialPareto && $("guidedDesignMultiple").checked;
  $("guidedDesignMultipleField").hidden = !materialPareto; $("guidedDesignMultiple").disabled ||= !materialPareto;
  $("guidedDesignMaterialsField").hidden = !severalMaterials; $("guidedDesignMaterials").disabled ||= !severalMaterials;
  $("guidedDesignMaterialField").hidden = !consumerDesign || severalMaterials;
  $("guidedDesignMaterial").disabled ||= !consumerDesign || severalMaterials;
  $("guidedDesignMaterialStatus").hidden = !consumerDesign || severalMaterials || !guidedDesignNomination?.invalidated;
  const nominatedCase = ["consumer_comparison", "consumer_pareto"].includes(objective) && (!guidedScenarioMode() || guidedMatrixMode());
  $("guidedDesignCaseField").hidden = !nominatedCase;
  $("guidedDesignCaseStatus").hidden = !nominatedCase;
  $("guidedDesignCase").disabled ||= !nominatedCase || !currentGuidedScenarioCases()?.keys?.length;
  const movingVertices = $("guidedDesignKind").value === "move", movingControls = $("guidedDesignKind").value === "move_control";
  const moving = movingVertices || movingControls;
  if (source && $("guidedDesign").checked && movingControls) ensureGuidedControls();
  $("guidedDesignVertexField").hidden = !movingVertices;
  $("guidedDesignControlField").hidden = !movingControls;
  $("guidedDesignControlStatus").hidden = !movingControls || !guidedControlProblem;
  $("guidedDesignCurveControls").disabled ||= !movingControls || !!guidedControlProblem;
  if (source && $("guidedDesign").checked && movingVertices) ensureGuidedDesignVertices();
  $("guidedDesignVertexStatus").hidden = !movingVertices || !guidedDesignVertexProblem;
  $("guidedDesignSlash").hidden = moving; $("guidedDesignMove").hidden = !moving;
  for (const id of ["guidedDesignPieces", "guidedDesignAxis", "guidedDesignAt", "guidedDesignMultiplier"]) $(id).disabled ||= moving;
  for (const id of ["guidedDesignDx", "guidedDesignDy"]) $(id).disabled ||= !moving;
  $("guidedDesignVertices").disabled ||= !movingVertices;
  $("guidedDesignVertices").disabled ||= !!guidedDesignVertexProblem;
  $("guidedDesignAdd").disabled = !source || !$("guidedDesign").checked || guidedDesignVariables.length >= 3;
  for (const { button, unavailable } of guidedDesignButtons) button.disabled = !source || !$("guidedDesign").checked || unavailable;
  const afterActive = !!source && guided && $("guidedDesign").checked;
  if (afterActive) ensureGuidedDesignAfterSources();
  const capEase = $("guidedDesignAfterKind").value === "cap_ease";
  const treatmentAfter = $("guidedDesignAfterKind").value === "treatment";
  $("guidedDesignAfterTrueFields").hidden = capEase || treatmentAfter;
  $("guidedDesignAfterCapFields").hidden = !capEase;
  $("guidedDesignAfterTreatmentFields").hidden = !treatmentAfter;
  $("guidedDesignAfterTreatmentSource").textContent = has("treatmentRequest") ?
    `Draft upload: ${$("treatmentRequest").files[0].name || "piece-treatment request"}. Add or Replace saves its original contents.` :
    "Choose a piece-treatment request above before adding a treatment step.";
  $("guidedDesignAfterKind").disabled = !afterActive;
  for (const id of ["guidedDesignAfterSeam", "guidedDesignAfterEnd", "guidedDesignAfterPiece",
    "guidedDesignAfterSeams", "guidedDesignAfterRatio"]) $(id).disabled = !afterActive || !!guidedDesignAfterProblem;
  $("guidedDesignAfterAdd").disabled = !afterActive || (!treatmentAfter && !!guidedDesignAfterProblem) ||
    (treatmentAfter && !has("treatmentRequest")) || guidedDesignAfter.length >= 16;
  $("guidedDesignAfterClear").disabled = !guidedDesignAfter.length;
  for (const { button, unavailable } of guidedDesignAfterButtons) button.disabled = !afterActive || unavailable;
  const stockMode = guidedStockMode(), cutting = $("guidedCutting").checked;
  for (const [mode, prefix] of [["roll", "guidedRoll"], ["finite", "guidedFinite"], ["job", "guidedJob"]]) {
    for (const suffix of ["Sources", "Goals", "Required"]) $(prefix + suffix).hidden = stockMode !== mode;
  }
  $("guidedRollPurchasing").hidden = stockMode !== "roll";
  $("guidedPurchasing").disabled = stockMode !== "roll";
  for (const id of ["guidedCombinedPurchasing", "guidedCombinedGoals", "guidedCombinedRequired"]) $(id).hidden = stockMode === "finite";
  $("guidedCombinedCost").disabled = stockMode === "finite";
  for (const [prefix, , scope] of guidedMetrics) {
    if (!scope) continue;
    const active = guidedStockScope(scope, stockMode);
    $(`${prefix}Goal`).disabled = !active || (scope !== "priced" && prefix !== "guidedOrderCost" && !cutting);
    $(`${prefix}Limit`).disabled = !active;
  }
  for (const [id, , scope] of guidedRequired) if (scope) $(id).disabled = !guidedStockScope(scope, stockMode);
  const rollFile = $("guidedCuttingSource").value === "file";
  $("guidedCuttingSource").disabled = !cutting || stockMode !== "roll";
  $("guidedRollForm").hidden = rollFile;
  for (const id of ["guidedCopies", "guidedGap", "guidedEdge", "guidedEnd"]) $(id).disabled = !cutting || stockMode !== "roll" || rollFile;
  $("guidedCutTimeGoal").disabled ||= !rollFile;
  for (const id of ["guidedSewTimeGoal", "guidedMakespanGoal", "guidedScheduledFeedGoal", "guidedMaxTardinessGoal", "guidedThreadLengthGoal", "guidedThreadCostGoal"]) $(id).disabled = !$("guidedSewing").checked;
  $("guidedOrderCostGoal").disabled ||= !$("guidedPurchasing").checked;
  $("guidedCombinedCostGoal").disabled ||= !$("guidedCombinedCost").checked;
  $("guidedInventory").disabled = !$("guidedMass").checked;
  $("clearGuidedInventory").disabled = !has("guidedInventory");
  $("guidedInventoryComplete").disabled = !$("guidedMass").checked || has("guidedInventory");
  $("guidedMassGoal").disabled = !$("guidedMass").checked;
  $("studyOnBody").disabled = guided;
  $("clearInterfaces").disabled = interfaceChange === null && interfaceReady;
  const saved = $("exchangeSource").value === "file";
  $("exchangeFile").hidden = !saved;
  $("exchangeReport").disabled = !saved;
  const exchangeReady = saved ? has("exchangeReport") : !!drape;
  $("exchangeStatus").textContent = saved ?
    (exchangeReady ? "The engine will check the saved surface when you calculate." : "Choose a saved report. No body model or new solve is needed.") :
    (drape ? "Using the current drape shown in the viewer." : "Run a fresh drape above or open a saved report.");
  for (const op of boundOperations) $(op).disabled ||= exchangeOps.includes(op) ? !exchangeReady : !bound;
  $("screen").disabled ||= guidedScreenMode() ? !$("guidedScreenBasis").value : !has("screenRequest");
  $("linearizeOrigin").disabled ||= !originSource?.allowEstimates || !$("originEstimates").checked ||
    [...originDomainFields.flat(), ...originRationaleFields].some(id => !$(id).value.trim());
  $("pressure").disabled ||= !has("compressionRequest");
  $("pressureTrial").hidden = !pressureSource;
  $("pressureCustom").hidden = $("pressureChoice").value !== "custom";
  $("pressureState").hidden = !pressureSource || !inspected || inspected !== pressureSource.selection || sections.get("pressure").section.hidden;
  $("pressureReturn").hidden = !pressureSource || steadySource() !== "selection";
  $("treatment").disabled ||= !has("treatmentRequest");
  $("useTreatment").disabled = !ready || !!pending || !preparedTreatment;
  $("garmentcode").disabled ||= !has("garmentcodeSource");
  $("useGarmentcode").disabled = !!pending || !preparedImport;
  $("checkGarmentcode").disabled = !ready || !!pending || !preparedImport;
  $("useGarmentcodeFit").disabled = !!pending || typeof preparedImport?.fit_spec_json !== "string";
  $("clearGarmentcodeAnnotations").disabled = !has("garmentcodeAnnotations");
  $("garmentcodeArcs").disabled = has("garmentcodeAnnotations");
  for (const id of ["garmentcodeArcSagitta", "garmentcodeArcLength"]) {
    $(id).disabled = has("garmentcodeAnnotations") || !$("garmentcodeArcs").checked;
  }
  $("vapor").disabled ||= !has("vaporRequest");
  const steady = steadySource(), comparing = steady === "comparison";
  const layers = activeSteadyLayers();
  $("steadyComparisonOption").disabled = !comparisonLayers;
  $("steadyEdit").hidden = !comparisonLayers || comparing;
  $("steadyEdit").disabled = $("steadyReset").disabled = !!pending;
  $("steadyCopy").hidden = !comparing;
  $("steadyRestore").hidden = steady === "file" || comparing;
  $("steadyRestore").disabled = !!pending;
  $("steadyForm").hidden = steady === "file" || comparing;
  $("steadyFile").hidden = steady !== "file";
  $("steadySelection").hidden = steady !== "selection";
  $("steadySelection").textContent = inspected ? $("steadyInspected").textContent + ". Uses the selection’s estimate policy." :
    "Uses the exact selection above, including its estimate policy.";
  $("steadyStack").hidden = steady !== "stack" && !comparing;
  const canAdd = ready && !pending && !!inspected && !!layers;
  $("steadyAdd").disabled = !canAdd || layers.length >= 256;
  $("steadyUndo").disabled = !layers?.length;
  $("steadyReverse").disabled = !!pending || !layers || layers.length < 2;
  $("steadyInspected").hidden = !inspected;
  $("steadyReturn").hidden = !canAdd || $("steadyStack").hidden;
  if (!$("steadyStack").hidden && layers) {
    for (const layer of layers) layer.replace.disabled = !canAdd;
  }
  const nist = steady === "nist";
  $("steadyExample").hidden = !nist && !steady.startsWith("fsri/");
  $("steadyConsentText").textContent = nist ?
    "Allow the published NISTIR 7282 property fits for both layers (estimates)" :
    "Allow estimated interpolation between this run’s readings (15–65 °C)";
  $("steadyExampleNote").textContent = nist ?
    "Aralite inside and Nomex III-Defender outside. The illustrative contact resistance is 0.005 m² K/W. The common heating range is 20–70 °C." :
    "The two instrument runs have different thicknesses. Their labels do not measure water content or isolate the effect of wetting.";
  $("thermalSteady").disabled ||= steady === "file" ? !has("steadyRequest") :
    steady === "stack" || comparing ? !layers?.length :
    steady === "selection" ? !$("selection").value.trim() : !$("steadyConsent").checked;
  $("thermalPoint").disabled ||= !$("selection").value.trim() || !$("thermalPointTemperature").value.trim() ||
    !Number.isFinite(Number($("thermalPointTemperature").value));
  const fromPoint = $("thermalFromPoint").checked, fromSteady = $("thermalFromSteady").checked;
  const fromReverse = $("thermalFromReverse").checked;
  $("historyReverseOption").hidden = $("thermalFromReverse").disabled = !historyReference?.reversible;
  $("historyReverseInfo").hidden = !fromReverse;
  $("thermalFileForm").hidden = fromPoint || fromSteady || fromReverse;
  $("thermalLayerForm").hidden = !fromPoint;
  $("thermalStackForm").hidden = !fromSteady;
  $("thermalTimeForm").hidden = !fromPoint && !fromSteady;
  const storage = steadyHistory?.storage;
  $("thermalFromSteady").disabled = !storage?.ready;
  $("thermalStackInfo").textContent = steadyHistory ?
    steadyHistory.description + " " + storage.message : "Calculate steady heat flow above first.";
  $("stackInitial").min = storage?.range?.[0] ?? "";
  $("stackInitial").max = storage?.range?.[1] ?? "";
  $("thermalInitial").textContent = thermalInitial ?
    `Start ${thermalInitial.id} at ${thermalInitial.temperature} °C.` : "Evaluate a material at its starting temperature above.";
  $("thermalHistory").disabled ||= fromReverse ? !historyReference?.reversible :
    fromSteady ? !storage?.ready : fromPoint ? !thermalInitial : !has("thermalRequest");
  microclimateControls();
  $("microclimate").disabled ||= microclimateMode() !== "form" && !has("microclimateRequest");
  viscoControls();
  $("lowerVisco").disabled ||= viscoMode() !== "form" && !has("viscoRequest");
  $("calibrate").disabled ||= !has("calibrationRequest");
  $("recoveryControls").hidden = $("calibrationMode").value !== "relaxation";
  $("recoveryFields").hidden = !$("compareRecovery").checked;
  $("stageInterface").disabled ||= !source || !interfaceReady || !calibratedPair;
  $("replaceCalibratedInterface").disabled = !!pending || !calibratedPair;
  for (const op of ["stripAcquisition", "stripExperiment", "stripHistory", "cylinderExperiment", "stripFit", "cylinderFit"]) $(op).disabled ||= !has(`${op}Request`);
  benchObservationControls();
  const benchPreset = $("benchKitPreset")?.value || "";
  for (const op of linkedResults) $(op + "Review").hidden = sections.get(op).section.hidden;
  $("benchSpecimen").hidden = benchPreset !== "specimen";
  $("benchRoll").hidden = benchPreset === "plan-25-trio";
  $("kitStock").hidden = !$("kitFinite").checked;
  $("benchKitFileField").hidden = $("benchDesignFileField").hidden = !!benchPreset;
  $("benchKit").disabled ||= !benchPreset && !has("benchKitRequest");
  $("benchCheckDesign").disabled ||= benchPreset === "plan-25-trio" || (!benchPreset && !has("benchCheckDesignRequest"));
  $("benchKitRequest").disabled = !!benchPreset;
  $("benchCheckDesignRequest").disabled = !!benchPreset;
  $("benchKit").textContent = benchPreset === "plan-25-trio" ?
    "Generate all three bench kits & certificates (ZIP)" : "Generate bench worksheet & SVG checklist";
  const studyReady = benchTrioMode() ? !!benchTrioCandidates :
    guided ? linkedDesignActive() ? has("fit") : studyCandidates.length > 0 : has("studyRequest");
  const combinationsReady = guided || !$("combinationMode").checked || combinationGroups.size > 0;
  const studyInputsReady = !!source && studyReady && combinationsReady &&
    (!studyUsesBody() || (has("body") && studyBodyReady()));
  const scenarioInputsReady = !!source && studyReady && combinationsReady && has("body") && studyBodyReady() &&
    (guidedScenarioMode() || has("scenarioRequest")) && (!guidedMatrixMode() || guidedScenarioDrafts.length > 0) &&
    (!guidedScenarioMode() || guidedMatrixMode() || motionMode !== "form" || guidedMotionKeyframes.length > 0);
  $("study").disabled ||= !studyInputsReady;
  $("scenario").disabled ||= !scenarioInputsReady;
  $("saveStudy").disabled = !!pending || !studyInputsReady;
  $("saveScenario").disabled = !!pending || !scenarioInputsReady;
  $("runSavedStudy").disabled = !ready || !!pending || !savedStudy || (!!savedStudy.body_model && !has("body")) ||
    (!!savedStudy.nedo_weights && !has("drapeNedoWeightsFile"));
  $("clearSavedStudy").disabled = !savedStudy && pending?.op !== "studyImport";
  $("exports").disabled ||= !has("measurements") || !has("fit");
  $("bodyCheck").disabled ||= !has("body") || (!has("measurements") && !has("bodyFitFile")) ||
    (has("bodyFitFile") && !$("bodyFitConsent").checked);
  $("fold").disabled ||= !has("measurements") || !has("fit") || !has("body");
  $("fold").disabled ||= has("bodyFitFile") && !$("bodyFitConsent").checked;
  $("clearBodyFit").disabled = !has("bodyFitFile");
  $("selfContact").disabled = !!outfit;
  rollOptionControls();
  $("cut").disabled ||= rollOptionsMode() !== "form" && !has("cutOptions");
  $("stock").disabled ||= !has("stockRequest");
  $("stockIdentities").disabled ||= !has("stockRequest");
  $("stockPrice").disabled ||= !has("stockRequest") || !has("stockPricing");
  $("clearStockRequest").disabled = !has("stockRequest");
  $("cutJob").disabled ||= !has("cutJobRequest");
  $("price").disabled ||= (rollOptionsMode() !== "form" && !has("cutOptions")) || !has("quotes") || !has("market");
  $("sew").disabled ||= !has("sewOptions");
  $("sewPreview").disabled ||= !currentSewingPreviewOperation();
  $("sewPrint").disabled = !!pending || $("sewOperationSheet").hidden;
  const previewBlocked = !!pending && pending.op !== "sewPreview";
  $("sewPreviewCell").disabled = !sewingPreviewSource?.requiresCell || previewBlocked;
  $("sewPreviewOperation").disabled = !currentSewingPreviewCell() || previewBlocked;
  for (const [id, form] of Object.entries(sheetConditionForms)) {
    const authored = sheetConditionsMode(id) === "form";
    $(id + "Form").hidden = !authored; $(id + "FileField").hidden = authored; $(id).disabled = authored;
    for (const [field] of form.fields) $(field).disabled = !authored;
    $(form.operation).disabled ||= !authored && !has(id);
  }
  exteriorControls("heatExterior", sheetConditionsMode("heatConditions") === "form", "heat");
  exteriorControls("guidedCoverageExterior", !!source && guidedScenarioMode() && steadyCoverageForm,
    "guidedCoverage", "guidedCoverageBare");
  const editMotion = !!source && guidedScenarioMode() && motionMode === "form";
  exteriorControls("guidedMotionHeatExterior", editMotion && $("guidedMotionHeat").checked, "guidedMotionHeat");
  exteriorControls("guidedMotionCoverageExterior", editMotion && $("guidedMotionCoverage").checked,
    "guidedMotionCoverage", "guidedMotionCoverageBare");
  exteriorControls("guidedMotionExposedExterior", editMotion && exposedFilms, "guidedMotionExposed");
  $("coverage").disabled ||= !has("map") || !has("coverageConditions");
  $("clearCoverageBridges").disabled = !has("coverageBridges");
  $("cancel").disabled = !pending;
  microclimateAdoptionControls();
}
function clear(keys) {
  if (keys.includes("thermalPoint")) thermalInitial = null;
  if (keys.includes("thermalSteady")) {
    steadyHistory = null;
    keys = [...keys, "steadyDelta"];
    $("steadyKeep").hidden = true;
    $("steadyDifference").replaceChildren();
  }
  if ((keys.includes("thermalPoint") && $("thermalFromPoint").checked) ||
      (keys.includes("thermalSteady") && $("thermalFromSteady").checked)) {
    if (pending?.op === "thermalHistory") start();
    if (!keys.includes("thermalHistory")) keys = [...keys, "thermalHistory"];
  }
  if (studySavedFor && keys.includes(studySavedFor)) keys = [...keys, "studySave"];
  if (keys.includes("thermalHistory")) {
    currentHistory = null;
    keys = [...keys, "historyDelta"];
    $("historyKeep").hidden = true;
    $("historyDifference").replaceChildren();
  }
  if (keys.includes("bind") && !keys.includes("treatment")) keys = [...keys, "treatment"];
  if (keys.includes("sew") && !keys.includes("sewPreview")) keys = [...keys, "sewPreview"];
  for (const key of keys) {
    for (const url of urls.get(key) || []) URL.revokeObjectURL(url);
    urls.delete(key);
    if (key === "stagedInterfaces") $("stagedInterfaceFiles").replaceChildren();
    if (sections.has(key)) {
      const s = sections.get(key); s.checkedGarment = null;
      if (s.coupon) { clear([key + "Readings"]); s.coupon = null; }
      if (patternTransfer?.op === key) patternTransfer.payload = null;
      s.section.hidden = true; s.links.replaceChildren();
      s.comparison.replaceChildren(); s.summary.textContent = ""; s.study = null; s.adoptions = [];
    }
    if (key === "fold") {
      showFoldCrossing();
      drape = null; $("viewer").hidden = true; $("viewer").removeAttribute("src");
    }
    if (key === "cut") {
      $("marker").hidden = true; $("marker").removeAttribute("src");
      $("cutOverview").hidden = true; $("cutThumbnail").removeAttribute("src");
    }
    if (key === "stock") { $("stockMarker").hidden = true; $("stockMarker").removeAttribute("src"); }
    if (key === "sewPreview") { $("sewingPreview").hidden = true; $("sewingPreview").removeAttribute("src"); }
    if (key === "sew") {
      sewingPreviewSource = null; $("sewPreviewControls").hidden = true;
      $("sewPreviewCell").replaceChildren(); $("sewPreviewOperation").replaceChildren();
      $("sewPreviewSummary").textContent = "";
      $("sewRunDetail").replaceChildren(); $("sewOperationSheet").hidden = true;
    }
    if (key === "bind") {
      if (patternTransfer) patternTransfer.payload = null;
      bound = null; $("boundSummary").textContent = "No current bound pattern."; $("bindFiles").replaceChildren();
    }
    if (key === "treatment") preparedTreatment = null;
    if (key === "benchKit") setBenchGeneratedTemplates([]);
    if (key === "benchTrio") {
      benchTrioCandidates = null;
      $("benchTrioReview").replaceChildren();
      $("benchTrioStatus").textContent = "Prepare the alternatives before running or saving a comparison.";
    }
    if (key === "benchObservationSave") {
      $("benchObservationFiles").replaceChildren(); $("benchObservationSaveStatus").textContent = "";
    }
    if (key === "rollOptionsDraft") $("rollOptionsFiles").replaceChildren();
    if (key === "microclimate") {
      microclimateExterior = null; microclimateExteriorProblem = ""; $("microclimateReplace").checked = false;
    }
    if (key === "studySave") {
      studySavedFor = null; $("studySaveFiles").replaceChildren(); $("studySaveStatus").textContent = "";
    }
    if (key === "savedStudy") $("savedStudyFiles").replaceChildren();
    if (key === "garmentcode") { preparedImport = null; $("useGarmentcodeFit").checked = false; }
    if (key === calibratedPair?.origin) {
      if (pending?.op === "stageInterface") start();
      calibratedPair = null;
      $("calibratedInterfaceSummary").textContent = "No current calibrated contact pair.";
      $("replaceCalibratedInterface").checked = false;
    }
  }
}
function rollOptionsMode() { return $("rollOptionsMode").value || "file"; }
function rollOptionControls() {
  const form = rollOptionsMode() === "form", nesting = form && $("rollNesting").checked;
  $("rollOptionsForm").hidden = !form;
  for (const suffix of rollOptionFields) $("roll" + suffix).disabled = !form;
  for (const suffix of ["NestingPasses", "NestingWork", "Consolidate"]) $("roll" + suffix).disabled = !nesting;
  $("rollConsolidationWork").disabled = !nesting || !$("rollConsolidate").checked;
  $("saveRollOptions").disabled = !form;
}
function authoredRollOptions() {
  const number = (suffix, label) => {
    const field = $("roll" + suffix), text = field.value.trim(), value = Number(text);
    if (field.validity?.badInput || !text || !Number.isFinite(value)) throw Error(`Supply a finite ${label}.`);
    return value;
  };
  const options = {
    copies: number("Copies", "garment copy count"), gap_mm: number("Gap", "piece gap in millimetres"),
    edge_margin_mm: number("Edge", "side margin in millimetres"), end_margin_mm: number("End", "end margin in millimetres"),
    width_basis: $("rollWidthBasis").value,
  };
  if ($("rollAllowance").value.trim() || $("rollAllowance").validity?.badInput) options.seam_allowance_mm = number("Allowance", "seam allowance in millimetres");
  if ($("rollMaximumLength").value.trim() || $("rollMaximumLength").validity?.badInput) options.maximum_marker_length_m = number("MaximumLength", "maximum marker length in metres");
  if ($("rollNesting").checked) {
    options.nesting = { passes: number("NestingPasses", "nesting pass count"), work_limit: number("NestingWork", "nesting work limit") };
    if ($("rollConsolidate").checked) options.nesting.consolidate_markers = { work_limit: number("ConsolidationWork", "marker consolidation work limit") };
  }
  return buildRollCutOptions(options);
}
function benchObservationMode() { return $("benchObservationMode").value || "file"; }
async function prepareBenchTrio(msg) {
  if (!sourceText || !benchTrioMode()) throw Error("Load a pattern and choose the three-material comparison first.");
  msg.pattern = sourceText;
  const scope = $("benchTrioTarget").value;
  if (scope === "default") msg.benchPieces = [];
  else if (scope === "all") msg.benchPieces = source.pieces.map(p => p.id);
  else if (scope === "pieces" && $("benchTrioPieces").selectedOptions.length) {
    msg.benchPieces = Array.from($("benchTrioPieces").selectedOptions, option => option.value);
  } else throw Error("Select at least one source piece or use the pattern default.");
  let total = new Blob([msg.pattern]).size;
  for (const id of Object.values(benchTrioFiles)) {
    const file = $(id).files[0];
    if (!file || file.size > MAX_BENCH_OBSERVATION_BYTES) throw Error("Choose three observation files of at most 4 MiB each.");
    total += file.size;
  }
  const pool = $("benchTrioInterfaces").files[0];
  if (total + (pool?.size ?? 0) > 64 * 1024 * 1024) throw Error("Pattern and observations exceed 64 MiB combined.");
  const [inputs, pairs] = await Promise.all([
    Promise.all(Object.entries(benchTrioFiles).map(async ([key, id]) => [key, await read(id)])),
    pool ? read("benchTrioInterfaces") : undefined,
  ]);
  msg.benchInputs = Object.fromEntries(inputs);
  if (pool) msg.benchInterfacePool = pairs;
}
function benchTrioResult(result) {
  const rows = result.archetypes, targets = result.target_piece_ids, simulated = result.simulated_target_piece_ids;
  const replaced = has("benchTrioInterfaces");
  if (result.schema !== "ftx-bench-trio-study/1" || rows?.length !== 3 ||
      !Object.keys(benchTrioFiles).every((key, i) => rows[i]?.archetype === key && typeof rows[i].changes_json === "string") ||
      (replaced && !rows.every(row => Number.isInteger(row.matched_interface_count) && row.matched_interface_count >= 0)) ||
      !targets?.length || !simulated?.length) {
    error("The three-material preparation is incomplete. Reload the workbench before trying again.");
    return { available: false };
  }
  const review = table($("benchTrioReview"), "Prepared materials", ["Material", "Evidence", "Sheet mechanics", "Friction pairs", "Bound pattern with self-contact"]);
  for (const row of rows) cells(review, [row.material_id, row.synthetic_lab_only ? "Synthetic" :
    row.real_specimen_qualified ? "Bench observations" : "Unqualified",
    row.simulation_ready ? "Ready" : row.mechanics_refusal?.message || "Unavailable",
    replaced ? `${row.matched_interface_count} matched` : "Original table",
    row.drape_materials_with_self_contact?.ready ? "Ready" : row.drape_materials_with_self_contact?.refusal?.message || "Unavailable"]);
  // The same guided builder supplies the original baseline, goals and process inputs. Preserve
  // the exact frozen changes because reserializing the selections in JS can change source hashes.
  benchTrioCandidates = rows.map(row => ({ key: row.archetype, changes: row.changes_json }));
  $("benchTrioStatus").textContent = `Original plus three alternatives prepared for ${targets.length} piece(s), including ${simulated.length} simulated. ` +
    "Choose goals below and run a manufacturing or body comparison. Readiness covers material inputs only.";
  return { target_piece_ids: targets, simulated_target_piece_ids: simulated,
    archetypes: rows.map(({ changes_json, ...evidence }) => evidence) };
}
function benchObservationControls() {
  const form = benchObservationMode() === "form";
  $("benchObservationForm").hidden = !form; $("benchIngestFileField").hidden = form;
  $("benchIngestRequest").disabled = form;
  $("benchIngest").disabled ||= form ? !benchObservationSource || !$("benchObservedConsent").checked : !has("benchIngestRequest");
  $("benchGeneratedTemplate").disabled = !benchGeneratedTemplates.length;
  $("benchUseGenerated").disabled = !form || !benchGeneratedTemplates.length;
  $("benchUseGenerated").textContent = benchGeneratedTemplates[0]?.name === "bench-cut-observations.json" ?
    "Start with the cut IDs (replaces current draft)" : $("benchKitPreset").value === "specimen" ?
    "Start a blank record with this lot and surfaces" : "Start a blank record from this kit";
  $("benchOpenSource").disabled = !form || !has("benchObservationSource");
  $("benchSaveObservations").disabled = !form || !benchObservationSource;
  const photoDisabled = !form || !benchObservationSource || !!pending;
  $("benchPhotoFile").disabled = $("benchPhotoOpen").disabled = photoDisabled;
  $("benchPhotoClear").disabled = !benchPhotoTransfer && !benchPhotoReport;
  $("benchPhotoConsent").disabled = photoDisabled || !(benchPhotoReport || has("benchPhotoFile"));
  $("benchPhotoApply").disabled = $("benchPhotoConsent").disabled || !$("benchPhotoConsent").checked;
  $("benchPhotoUndo").disabled = photoDisabled || !benchObservationSource?.photos.length;
  for (const [key] of BENCH_FIELDS) $("bench" + key).disabled = !form || !benchObservationSource;
  $("benchMassRows").disabled = !form || !benchObservationSource ||
    !!($("benchMassFit").value.trim() || $("benchMassCheck").value.trim());
  if ($("benchMassRows").value.trim()) $("benchMassFit").disabled = $("benchMassCheck").disabled = true;
  $("benchObservedConsent").disabled = !form || !benchObservationSource;
  $("benchPractice").disabled = !form || !benchObservationSource || benchObservationSource.document.synthetic_lab_only === true;
  const partner = benchObservationSource?.partner;
  $("benchAttachPartner").disabled = !form || !benchObservationSource || !inspected || !!pending || !!partner?.selectionJson ||
    (!partner && !!benchObservationSource.document.unlike_friction?.length);
  $("benchPairFields").hidden = !partner;
  $("benchDetachPartner").hidden = !partner?.added;
  $("benchDetachPartner").disabled = !partner?.added || !!pending ||
    BENCH_FIELDS.some(([key]) => key.startsWith("Pair") && $("bench" + key).value.trim());
  $("benchAdmitPair").disabled = !form || !partner?.selectionJson;
}
function benchObservationFields() {
  return {MassRows:$("benchMassRows").value,
    ...Object.fromEntries(BENCH_FIELDS.map(([key]) => [key, $("bench" + key).value]))};
}
function previewBenchScale() {
  const box = $("benchScalePreview"), raw = $("benchMassRows").value;
  box.replaceChildren();
  if (!benchObservationSource || !raw.trim()) return;
  try {
    const unit = benchObservationSource.document.mass.unit;
    const {samples} = benchScaleReadings(raw, unit);
    const preview = table(box, "Areal mass by square (preview rounded to 12 significant digits)", ["Cut", "Role", unit]);
    for (const {id, part, value} of samples) {
      cells(preview, [id, part.toUpperCase(), value === null ? "Incomplete" : String(Number(value.toPrecision(12)))]);
    }
  } catch (e) { box.textContent = e.message; }
}
function invalidateBenchObservations(resetConsent = true) {
  ++benchObservationRead;
  if (resetConsent) $("benchObservedConsent").checked = false;
  clear(["benchObservationSave"]);
  if (preparedBy === "benchIngest") {
    resetOriginSource(); ++selectionRead; preparedBy = null; inspected = null;
    $("selection").value = ""; $("detail").textContent = ""; $("capabilities").replaceChildren();
    invalidateThermalSelection();
  }
  invalidate(["benchIngest"], true);
}
function setBenchGeneratedTemplates(files, layout) {
  benchGeneratedTemplates = files.filter(f => typeof f.text === "string" &&
    /(?:^|\/)(?:bench-observations-template|observations_template)\.json$/.test(f.name));
  const request = files.find(f => f.name === "bench-kit-request.json");
  const planned = request && JSON.parse(request.text).unlike_counterface;
  if (layout || planned) {
    const source = benchGeneratedTemplates[0];
    const kind = $("benchKitPreset").value === "specimen" ? "specimen" : "template";
    const draft = {name:layout ? "bench-cut-observations.json" : "bench-partner-observations.json", mime:"application/json",
      text:benchCutDraft(source.text, kind, layout?.samples ?? [], planned)};
    benchGeneratedTemplates = [{...draft, draft:true}];
    files.push(draft);
  }
  $("benchGeneratedTemplate").replaceChildren();
  benchGeneratedTemplates.forEach((f, index) => {
    const option = document.createElement("option"); option.value = String(index); option.textContent = f.name;
    $("benchGeneratedTemplate").append(option);
  });
  $("benchGeneratedTemplate").value = benchGeneratedTemplates.length ? "0" : "";
}
function installBenchObservations(next) {
  // Parse and validate a candidate before replacing a user's partially recorded specimen.
  invalidateBenchObservations(); benchObservationSource = next;
  for (const [key] of BENCH_FIELDS) $("bench" + key).value = next.fields[key];
  $("benchMassRows").value = next.fields.MassRows;
  $("benchMassUnit").textContent = "(" + next.document.mass.unit + ")";
  previewBenchScale();
  $("benchObservationMode").value = "form";
  $("benchAdmitPair").checked = false;
  showBenchPhotos();
  const d = next.document;
  benchObservationIdentity(d);
  $("benchObservationUnits").textContent = `Retained units: mass ${d.mass.unit}; stack height ${d.thickness.unit}; ` +
    `cantilever overhang ${d.bending.overhang_unit}; body/form angles ${d.friction_skin.angle_unit}; ` +
    `self angles ${d.friction_self.angle_unit}; strip lengths ${d.membrane_strips.length_unit}; loads N. ` +
    `Thickness pressure declaration: ${d.thickness.applied_pressure_kpa == null ? "unspecified" : `${d.thickness.applied_pressure_kpa} kPa`}; native ingestion refuses a nonzero value.`;
  clear(["benchObservationSource"]); $("benchObservationSourceFiles").replaceChildren();
  link("benchObservationSource", $("benchObservationSourceFiles"),
    { name: "bench-original-observations-source.json", text: next.raw, mime: "application/json" });
  controls();
}
function benchObservationIdentity(d) {
  $("benchPractice").checked = d.synthetic_lab_only === true;
  const pair = benchObservationSource.partner, planned = d.conditioning.notes?.bench_planned_partner;
  $("benchPartnerStatus").textContent = pair ?
    `${pair.id} · ${pair.digest}. ${pair.selectionJson ? "Revision attached." : "Reattach the original selection to stage this pair."}` :
    d.unlike_friction?.length ? "Existing partner series retained as supplied." :
    planned ? "Planned partner · " + planned : "No partner attached.";
  $("benchObservationIdentity").textContent = `${d.name} (${d.material_id}), ${d.form}. ` +
    ($("benchPractice").checked ? "Synthetic-lab record. No real-specimen qualification. " : "Native checks pending. ") +
    `Evidence classes by channel · ${["mass", "thickness", "bending", "friction_skin", "friction_self", "membrane_strips"].map(k => `${k} (${d[k].evidence})`).join(", ")}. ` +
    (pair ? "Partner slip readings in degrees." : `${d.unlike_friction?.length || 0} existing unlike-material friction series retained unchanged.`);
}
function clearBenchPhotoReturn() {
  if (benchPhotoTransfer) benchPhotoTransfer.target.postMessage(
    {type:"ftx-materials-photo-cancelled",token:benchPhotoTransfer.token},new URL(import.meta.url).origin);
  benchPhotoTransfer = benchPhotoReport = null;
  clear(["benchPhoto"]);
  $("benchPhotoLinks").replaceChildren();
  $("benchPhotoReturn").textContent = "";
  $("benchPhotoConsent").checked = false;
  $("benchPhotoError").textContent = "";
  ++benchObservationRead;
}
function benchPhotoDistances(p) {
  return `loaded gauge ${p.gauge_mm} mm (σ ${p.gauge_sigma_mm} mm)` +
    (p.width_mm == null ? "" : ` · width ${p.width_mm} mm (σ ${p.width_sigma_mm} mm)`);
}
function showBenchPhotos() {
  clearBenchPhotoReturn();
  $("benchPhotoFile").value = "";
  const box = $("benchPhotoStatus");
  box.replaceChildren();
  for (const p of benchObservationSource.photos) {
    const line = document.createElement("p");
    line.textContent = `${p.id} · ${p.load_n} N · photo ${p.image_sha256.slice(0,12)} · ${benchPhotoDistances(p)}`;
    box.append(line);
  }
}
async function benchFileText(file) {
  if (file.size > MAX_BENCH_OBSERVATION_BYTES) throw Error("Bench observations are limited to 4 MiB.");
  const bytes = await file.arrayBuffer();
  if (bytes.byteLength > MAX_BENCH_OBSERVATION_BYTES) throw Error("Bench observations are limited to 4 MiB.");
  return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
}
async function fillBenchPhoto(undo) {
  const file = benchPhotoReport ?? $("benchPhotoFile").files[0];
  if (!benchObservationSource || pending || (!undo && (!file || !$("benchPhotoConsent").checked))) return;
  const rev = ++benchObservationRead;
  try {
    const report = undo ? undefined : JSON.parse(await benchFileText(file));
    if (rev !== benchObservationRead || pending) return;
    const {document:doc} = benchObservationSource;
    const result = benchStripPhoto(doc, $("benchStripRows").value, report);
    benchObservationSource.photos = result.photos;
    $("benchStripRows").value = result.rows;
    showBenchPhotos();
    benchObservationIdentity(doc);
    invalidateBenchObservations();
  } catch (e) {
    if (rev === benchObservationRead) $("benchPhotoError").textContent = e.message + " Existing readings kept.";
  }
}
async function loadBenchObservations() {
  const file = $("benchObservationSource").files[0], kind = $("benchOpenKind").value || "template";
  if (!file) return;
  const rev = ++benchObservationRead;
  try {
    const raw = await benchFileText(file);
    if (rev !== benchObservationRead) return;
    const next = openBenchObservations(raw, kind);
    if (rev === benchObservationRead) installBenchObservations(next);
  } catch (e) { if (rev === benchObservationRead) { error(String(e.message || e)); controls(); } }
}
function error(message) { $("error").textContent = message; $("error").hidden = false; }
function showFoldCrossing(reason = "", offer = false) {
  $("foldCrossing").hidden = !reason;
  $("foldCrossingReason").textContent = reason;
  $("retryFold").hidden = !offer;
  $("retryFold").textContent = offer ?
    `Retry with start repulsion (${$("drapeRepulsionMm").value} mm, stiffness ${$("drapeRepulsionStiffness").value}, every ${$("drapeRepulsionPeriod").value} iterations, max ${$("drapeRepulsionMaxChecks").value} checks)` : "";
}
function steadySource() { return $("steadySource").value || "selection"; }
function invalidateThermalSelection() {
  const keys = steadySource() === "selection" ? ["thermalPoint", "thermalSteady"] : ["thermalPoint"];
  if (keys.includes(pending?.op)) start();
  clear(keys); controls();
}
function start() {
  if (worker) worker.terminate();
  showFoldCrossing();
  const generation = ++epoch;
  ready = false; pending = null;
  $("status").textContent = "Loading local material engine…"; controls();
  try { worker = new Worker(new URL("./materials-worker.js", import.meta.url), { type: "module" }); }
  catch (e) { error(String(e.message || e)); return; }
  worker.onmessage = ({ data: msg }) => {
    if (generation !== epoch) return;
    if (msg.type === "ready") {
      ready = true; $("status").textContent = "Ready. Inspect a material or load a pattern."; controls();
      if (openStudioExample) { openStudioExample = false; void loadStudioExample(); }
      return;
    }
    if (msg.type === "loadError") { ready = false; error(`Cannot load web/pkg: ${msg.message}. Build the browser bundle first.`); controls(); return; }
    if (msg.request !== pending?.id) return;
    if (msg.type === "progress") { $("progress").textContent = msg.text; return; }
    const request = pending, op = request.op; pending = null;
    if (msg.type === "error") {
      error(msg.message); $("status").textContent = `${op} refused; no current result published.`;
      if (op === "pressure") $("pressureError").textContent = msg.message;
      const settings = request.garmentInputs?.drapeSettings;
      // The refusal code also covers cloth against the body. Only cloth pairs can use this repair.
      if (op === "fold" && !msg.fatal && settings?.self_contact_mm > 0 && !settings.start_self_repulsion &&
          /^(?:Error: )?refused \(intersecting_start\): cloth triangles \d+ and \d+ intersect\b/.test(msg.message)) {
        showFoldCrossing(msg.message, true);
      }
      if (msg.fatal) { ready = false; error(`${msg.message}. Reload this page to restart the engine.`); }
    } else if (msg.type === "result") {
      show(op, msg, request);
      $("status").textContent = op === "sew" && msg.result.expansionRefusal ?
        "Sewing plan available. Stitch expansion refused. Review the limit in the sewing result." :
        `${op} complete. Results describe only the retained inputs.`;
    }
    $("progress").textContent = ""; controls();
    if (msg.type === "result" && request.studio === studioRevision) {
      if (op === "catalog") {
        $("catalog").value = studioLinen;
        void execute("inspect", studioRevision);
      } else if (op === "inspect") {
        $("assign").click();
        void execute("bind", studioRevision);
      } else if (op === "bind") {
        void execute("cut", studioRevision);
      } else if (op === "cut") {
        $("status").textContent = "Linen example ready. The cut layout and source-backed properties are available below.";
      }
    }
  };
  worker.onerror = e => {
    if (generation !== epoch) return;
    pending = null; ready = false; clear(["bind", ...operations]);
    error(e.message || "The worker failed; reload the page."); controls();
  };
}
function invalidate(keys, dependentOnly = false) {
  if (keys.includes("sew") && !keys.includes("sewPreview")) keys = [...keys, "sewPreview"];
  if (pending && (pending.op === "studyImport" || !dependentOnly || keys.includes(pending.op))) start(); // terminate affected Rust work; never wait for its stale success
  clear(keys); $("error").hidden = true; $("progress").textContent = ""; controls();
}
function selectStockRequest(raw) {
  selectedStockRequest = raw; $("stockRequest").value = "";
  clear(["selectedStock"]); $("selectedStockFiles").replaceChildren();
  $("selectedStockNote").hidden = raw === null;
  if (raw !== null) link("selectedStock", $("selectedStockFiles"),
    { name: "selected-stock-request.json", text: raw, mime: "application/json" });
  invalidate(["stock", "stockIdentities", "stockPrice", ...guidedSourceStudies("stockRequest")], true);
}
function link(key, parent, f) {
  const url = URL.createObjectURL(new Blob([f.bytes || f.text], { type: f.mime }));
  if (!urls.has(key)) urls.set(key, []); urls.get(key).push(url);
  const a = document.createElement("a"); a.href = url; a.download = f.name; a.textContent = f.name; parent.append(a);
  return url;
}
// These are displays of retained production outcomes, not a second scorer or physics engine.
const available = outcome => outcome?.status === "available" ? outcome.result : null;
const state = outcome => outcome?.status === "available" ? "Available" :
  outcome?.status === "not_requested" ? "Not requested" : outcome?.status === "refused" ?
  `Refused: ${outcome.refusal?.message || "See report"}` : "Unavailable";
const metric = value => typeof value === "number" && Number.isFinite(value) ? String(value) : "Unknown";
function bodyCheckResult(parent, report) {
  const body = report.body, imported = body.shape_source?.kind === "accepted_multi_frame_fit";
  const note = document.createElement("p");
  note.textContent = (imported ? "Accepted image-fit shape reused without refitting. " : "Body fitted to the supplied targets. ") +
    "Predictions are MODEL_FIT. Targets may include priors. No cloth was simulated; these differences do not change measurement readiness or establish physical fit.";
  parent.append(note);
  const rows = imported ? body.measurement_comparison || [] :
    Object.entries(body.fit?.tape || {}).map(([name, row]) => ({ name, ...row }));
  const t = table(parent, "Model predictions compared with supplied targets", ["Target", "Target mm", "Body mm (MODEL_FIT)",
    "Body − target mm", "Supplied σ mm", ...(imported ? [] : ["Fit scale mm", "Residual / fit scale"])]);
  const signed = value => typeof value === "number" && Number.isFinite(value) ? (value > 0 ? "+" : "") + value : "Unavailable";
  for (const row of rows) cells(t, [row.name, metric(row.target_mm), metric(row.body_mm), signed(row.residual_mm),
    row.sigma_mm == null ? "Not supplied" : metric(row.sigma_mm),
    ...(imported ? [] : [metric(row.effective_sigma_mm), signed(row.normalized_residual)])]);
  if (!rows.length) { const empty = document.createElement("p"); empty.textContent = "No supplied tape targets to compare."; parent.append(empty); }
  const unavailable = body.tape_evaluation?.unavailable_fields;
  if (Array.isArray(unavailable) && unavailable.length) {
    const missing = document.createElement("p"); missing.textContent = "Unavailable model predictions: " + unavailable.join(", ") + ". No missing section is inferred."; parent.append(missing);
  }
  if (body.tape_evaluation?.status === "UNAVAILABLE") {
    const failed = document.createElement("p"); failed.textContent = "Model tape evaluation unavailable: " +
      (body.tape_evaluation.reason || "See the original report."); parent.append(failed);
  }
  if (!imported) {
    const scale = document.createElement("p"); scale.textContent = "Fit scale is the larger of supplied uncertainty and the existing fitting tolerance. Scaled residuals are diagnostics, not confidence intervals."; parent.append(scale);
    const mass = body.fit?.weight_kg;
    if (mass) {
      const weight = table(parent, "Body mass compared with the fitting target",
        ["Target source", "Target kg", "Model kg", "Model − target kg", "Fit scale kg"]);
      cells(weight, [mass.target_source === "wearer.bmi" ? "BMI and stature" : "Supplied weight",
        metric(mass.target_kg), metric(mass.body_kg), signed(mass.residual_kg), metric(mass.effective_sigma_kg)]);
    }
  }
  if (report.model_fit_measurements?.records.length) {
    const estimates = table(parent, "Body estimates for missing dimensions",
      ["Dimension", "MODEL_FIT mm", "σ mm", "Basis for σ", "Fit target"]);
    for (const record of report.model_fit_measurements.records)
      cells(estimates, [record.name, metric(record.value_mm), metric(record.sigma_mm), record.notes,
        record.fit_target_provenance === "CHART_PRIOR" ? "Chart prior only" : "No target"]);
  }
  return { body_source: imported ? "Accepted shape, no refit" : "Tape-fitted MODEL_FIT shape",
    model_mass_kg: body.mass_kg, fit_iterations: body.fit?.iterations, cloth_simulated: report.cloth_simulated };
}
const vaporMetric = (result, name, format = metric) => format(result?.[name]) +
  (result?.reported_bounds?.[name] ? `; reported range [${result.reported_bounds[name].map(metric).join(", ")}]` : "");
function vaporBoundsNote(parent, result, label = "Vapor source bounds") {
  if (!result || !Object.hasOwn(result, "reported_bounds")) return;
  const note = document.createElement("p");
  note.textContent = `${label}: ` + (result.reported_bounds ?
    "complete reported resistance endpoints propagated through the fixed geometry, pressures, films, interfaces and latent-heat conversion. " +
    "These conditional ranges are not confidence intervals or uncertain-geometry, moisture or empirical garment predictions." :
    `unavailable${result.bounds_unavailable?.length ? ` — ${result.bounds_unavailable.join("; ")}` : ""}. ` +
    "Nominal results remain visible; missing bounds are not replaced with an exact range.");
  parent.append(note);
}
function table(parent, caption, headings) {
  const t = document.createElement("table"), c = document.createElement("caption"), head = document.createElement("tr");
  c.textContent = caption; t.append(c);
  for (const label of headings) { const th = document.createElement("th"); th.scope = "col"; th.textContent = label; head.append(th); }
  t.append(head); parent.append(t); return t;
}
function cells(t, values) {
  const row = document.createElement("tr");
  for (const value of values) { const td = document.createElement("td"); td.textContent = value; row.append(td); }
  t.append(row);
  return row;
}
function benchKitResult({comparison:parent, links}, kit, files) {
  if (kit.layoutRefusal || kit.layout) {
    const r = kit.layout, note = document.createElement("p");
    if (kit.layoutRefusal) note.textContent = "No swatch layout. " + kit.layoutRefusal;
    else {
      const heading = document.createElement("h4");
      heading.textContent = `${r.count} swatches · ${r.width} mm wide × ` +
        (r.stock ? `${r.length} mm long · stock ${r.stock}` : `${Math.ceil(r.length)} mm long (length rounded up)`);
      parent.append(heading);
      const map = files.find(f => f.name === "bench-map.svg");
      if (map) {
        const zoom = document.createElement("a"), img = document.createElement("img");
        zoom.href = img.src = link("benchKit",links,map);
        zoom.target = "_blank"; zoom.rel = "noopener";
        img.alt = "Open the swatch map with sample IDs, grip positions and grain direction";
        zoom.append(img); parent.append(zoom);
      }
      const saving = r.nesting?.saved_length_m || 0;
      note.textContent = `Kit ${kit.worksheet_sha256.slice(0,12)} · ${(r.utilization*100).toFixed(1)}% used in this single-ply layout. ` +
        (saving > 0 ? `Compaction saved ${Number((saving*1000).toFixed(2))} mm over the shelf layout. ` : "") +
        (r.nesting?.budget_exhausted ? "The search reached its work limit. A shorter layout may exist. " : "") +
        (r.stock ? "The remaining stock file reserves every planned cut. Use it only if the cuts match. " : "") +
        "Reserve CHECK squares and strips before testing. Mark 25 mm grips at both ends of each S strip. " +
        "Use the cut IDs in the observation recorder. Measure the actual cuts." +
        (r.previewRefusal ? " Map unavailable. " + r.previewRefusal : "");
    }
    parent.append(note);
  }
  const cuts = table(parent, `${kit.name} · lot ${kit.lot_id} · ${kit.supplier_id} · planned ${kit.test_date}`,
    ["Test", "Pieces", "Cut size (mm)", "Procedure"]);
  for (const item of kit.swatches) {
    cells(cuts, [item.id.replaceAll("_", " "), item.quantity, item.dimensions_mm.join(" × "), item.procedure]);
  }
  return { material_id: kit.material_id, form: kit.form, min_repeats: kit.min_repeats,
    required_conditioning: kit.required_conditioning, advisories: kit.advisories,
    next: "Print the checklist at actual size. Check its scale and set aside the CHECK samples before testing." };
}
function benchDesignResult(parent, report) {
  const additions = table(parent, "Additional tests suggested by the planning model",
    ["Test", "Rank before", "Rank after", "Change in regularized log determinant"]);
  for (const item of report.recommended_additions) {
    cells(additions, [item.description, item.rank_before, item.rank_after, metric(item.delta_regularized_log_det)]);
  }
  return { rank: report.rank, parameter_count: report.parameter_count, identifiable: report.identifiable,
    unidentifiable_combinations: report.unidentifiable_combinations, planning_prior_only: report.planning_prior_only,
    scope: "The design check uses assumed material properties. Physical measurements and independent checks are still required." };
}
function benchIngestResult(parent, report) {
  const d = report.diagnostics, material = report.material;
  const checks = table(parent, report.synthetic_lab_only ? "Synthetic practice run · no physical qualification" :
    `${material.name} · lot ${material.structure.lot_id} · held-out errors` +
    (report.real_specimen_qualified ? "" : " · no physical qualification"),
    ["Test", "FIT", "CHECK", "Error measure", "RMS", "Peak"]);
  const row = (label, channel, measure, rms, peak) => cells(checks, [label,
    channel.fit_count ?? channel.fit_stations, channel.check_count ?? channel.check_stations, measure, metric(rms), metric(peak)]);
  for (const [label, channel] of [["Mass per area", d.mass], ["Unloaded thickness", d.thickness]]) {
    row(label, channel, channel.check_metric, channel.check_rms_residual, channel.check_peak_residual);
  }
  row("Bending", d.bending, "Relative overhang", d.bending.check_rms_rel_overhang, d.bending.check_peak_rel_overhang);
  row("Strip stations", d.membrane, "Relative force", d.membrane.check_rms_rel_force, d.membrane.check_peak_rel_force);
  const width = d.membrane.width_check;
  if (width) {
    const unit = width.length_unit;
    const display = value => metric(Number(value.toPrecision(10)));
    const verdict = width.max_abs_error == null ? "No declared limit · diagnostic only" :
      `Within the declared ${width.max_abs_error} ${unit} limit`;
    const labels = ["Cut", "Station", "Load (N)", `Observed (${unit})`, `Predicted (${unit})`, `Predicted − observed (${unit})`];
    const readings = table(parent, `Held-out strip widths · ${width.readings.length} of ${d.membrane.check_stations} CHECK loads · ${verdict}` +
      ` · RMS ${display(width.rms_error)} ${unit} · peak ${display(width.peak_abs_error)} ${unit} · Full precision in the report`, labels);
    readings.className = "strip-widths";
    for (const item of width.readings) {
      const row = cells(readings, [item.id, item.station, metric(item.load_n), metric(item.observed), display(item.predicted), display(item.error)]);
      labels.forEach((label, i) => { row.children[i].title = label; });
    }
  }
  for (const channel of [d.friction_skin, d.friction_self, ...d.unlike_friction]) {
    row(`${channel.property} · ${channel.counterface}`, channel, "Absolute μ", channel.check_rms_abs_mu, channel.check_peak_abs_mu);
  }
  if (d.unlike_friction.length) {
    const pairs = table(parent, "Inclined-plane contacts", ["Tested pair", "FIT μ", "Combined σ", "95% bootstrap interval"]);
    for (const channel of d.unlike_friction) {
      cells(pairs, [channel.property, metric(channel.mu_mean), metric(channel.combined_sigma), channel.bootstrap_ci95.join(" – ")]);
    }
  }
  const properties = table(parent, "Frozen material properties", ["Property", "Value", "Unit", "Bounds", "Evidence"]);
  for (const [key, p] of Object.entries(material.properties)) {
    cells(properties, [key, metric(p.value), p.unit, p.bounds?.join(" – ") || "Unknown", p.evidence]);
  }
  return { material_id: material.id, lot_id: material.structure.lot_id, synthetic_lab_only: report.synthetic_lab_only,
    mechanics_ready: report.mechanics_ready, missing_mechanics: report.missing_mechanics,
    real_specimen_qualified: report.real_specimen_qualified, empirical_validation_claim: report.empirical_validation_claim,
    fit_claim: report.fit_claim, material_sha256: report.material_sha256 };
}
function boundContacts(parent, binding) {
  if (!binding.pattern?.fabric?.interfaces?.length) return;
  const check = binding.drape_materials_with_self_contact;
  if (check?.ready === false) {
    const reason = document.createElement("p");
    reason.textContent = "Contact inputs unavailable. " + check.refusal.message;
    parent.append(reason);
    return;
  }
  // Follow the native material order. A stored interface can involve an
  // unsimulated piece, so enumerating the pattern's table would overstate use.
  const {contact_material_order:order, self_friction_matrix:mu, records} = check?.value ?? {};
  if (!order?.length || !mu) return;
  const names = order.map(hash => `${records[hash].record.normalized.id} · ${hash.slice(0,8)}`);
  const box = document.createElement("div"); box.className = "comparison"; parent.append(box);
  const t = table(box, "Friction coefficients for self-contact · same sheet on the diagonal · 6 significant digits",
    ["Sheet and revision", ...names]);
  for (const [i,name] of names.entries()) cells(t, [name, ...mu[i].map(value => String(Number(value.toPrecision(6))))]);
}
function detail(parent, title, value) {
  const d = document.createElement("details"), s = document.createElement("summary"), pre = document.createElement("pre");
  s.textContent = title; d.append(s, pre); parent.append(d);
  // Large material snapshots are formatted only when inspected. Downloaded reports stay raw.
  let shown = false;
  d.addEventListener("toggle", () => { if (d.open && !shown) { pre.textContent = text(value); shown = true; } });
}
function stockIdentitiesResult(parent, identities) {
  const t = table(parent, "Physical stock for exact offer binding",
    ["Inventory item", "Stock ID", "Used by this layout", "Gross area (m²)", "Stock SHA-256", "Material SHA-256"]);
  for (const row of identities) cells(t, [String(row.stock_index + 1), row.stock_id,
    row.used ? "Used" : "Unused", metric(row.gross_area_m2), row.stock_sha256, row.material_sha256]);
  return { stock_items: identities.length, scope: "Exact inventory identities; no price, reservation or metrology claim" };
}
function stockPriceResult(parent, r) {
  const total = table(parent, "Complete finite-stock order",
    ["Complete offer coverage", "Observed capacity coverage", `Complete whole-item total (${r.currency})`]);
  cells(total, [r.complete_offer_coverage ? "Complete" : "Incomplete; required prices unknown",
    r.complete_observed_quantity_coverage ? "Observed sufficient" : "Not fully observed",
    metric(r.least_observed_independent_order_total)]);
  stockIdentitiesResult(parent, r.stocks.map(row => row.identity));
  const t = table(parent, "Whole-item prices for the current finite-stock layout",
    ["Physical stock", "Required by layout", "Chosen offer", `Whole-item cost (${r.currency})`, "Binding diagnostic"]);
  for (const row of r.stocks) {
    cells(t, [row.identity.stock_id, row.identity.used ? "Yes" : "No",
      row.least_observed_offer_id || (row.identity.used ? "No admitted offer" : "Unused; no price required"),
      metric(row.least_observed_order_cost), row.binding_refusal?.message || "None"]);
    const offers = table(parent, `${row.identity.stock_id}: dated whole-item offers`,
      ["Offer", "Observation", "Status", "Order quantity", `Whole-item cost (${r.currency})`, "Observed capacity"]);
    for (const offer of row.offers) cells(offers, [offer.quote.offer_id,
      offer.quote.observed_at || `${offer.quote.observed_on} (date only)`,
      offer.quote.offer_id === row.least_observed_offer_id ? "Selected" : "Eligible alternative",
      `${metric(offer.order_quantity)} ${offer.quote.unit}`, metric(offer.order_cost),
      offer.quantity_sufficiency_observed ? "Observed sufficient" : "Not fully observed"]);
    for (const excluded of [...row.source_exclusions, ...row.stock_exclusions]) cells(offers, [excluded.quote.offer_id,
      excluded.quote.observed_at || `${excluded.quote.observed_on} (date only)`, `Excluded: ${excluded.reason}`,
      "Not ordered", "Unknown", "Not admitted"]);
    for (const source of row.source_refusals) cells(offers, [source.offer_id, "Unknown",
      `Refused: ${source.refusal.message}`, "Not ordered", "Unknown", "Not admitted"]);
    detail(parent, `${row.identity.stock_id}: original offers, source exclusions and binding diagnostics`, row);
  }
  detail(parent, "Comparable market and original pricing request", r.request);
  const note = document.createElement("p");
  const market = r.request.market;
  note.textContent = `Market: ${r.currency}; ${market.region}; ${market.quality}; ${market.terms}. Evaluated at ${market.as_of_at || market.as_of} UTC. ` +
    "Only used physical items contribute to the complete total, once per item. An unknown required price keeps the total unknown. " +
    "Current pricing does not change the stock request's layout objective or prove the cheapest layout. " +
    "Dates, capacity, source exclusions and whole-item terms come from the shared quote engine. No reservation, checkout or hardware execution occurs.";
  parent.append(note);
  return { schema: r.schema, complete_offer_coverage: r.complete_offer_coverage,
    complete_observed_quantity_coverage: r.complete_observed_quantity_coverage,
    currency: r.currency, least_observed_independent_order_total: r.least_observed_independent_order_total,
    execution_authorized: r.execution_authorized };
}
function procurementResult(parent, r) {
  if (r.schema === "ftx-cut-procurement/3") return splitProcurementResult(parent, r);
  const grouped = Array.isArray(r.material_orders);
  for (const row of (grouped ? r.material_orders : r.roll_prices) || []) {
    const sample = row.sample, scope = sample.scope;
    const label = grouped ? `Material order ${row.material_order_index + 1}` : `Roll ${row.roll_index + 1}`;
    const note = document.createElement("p");
    note.textContent = `${label}: ${metric(row.required_stock_area_m2)} m² of stock. ` +
      (grouped ? `Markers ${row.roll_indices.map(i => i + 1).join(", ")} require ${row.marker_lengths_m.map(metric).join(", ")} m respectively; ` +
        `total ${metric(row.required_length_m)} m, longest continuous segment ${metric(row.required_continuous_length_m)} m. ` +
        "Minimum quantity, order increments and available stock apply once to the combined material order. " :
        (row.required_length_m == null ? "" : `The marker requires one continuous ${metric(row.required_length_m)} m cut. `)) +
      `Evaluated at ${scope.as_of_at || `${scope.as_of} (date only)`} UTC. ` +
      `Market: ${scope.currency}; ${scope.region}; ${scope.quality}; ${scope.terms}. ` +
      "The report retains the latest observed offer and its exclusion; an older price is not substituted. " +
      "A source continuous-cut limit is an upper limit, not a guarantee of continuous inventory.";
    parent.append(note);
    const entries = [...sample.offers.map(offer => ({ offer, quote: offer.quote })),
      ...(sample.excluded_offers || []).map(excluded => ({ excluded, quote: excluded.quote }))];
    const hasPriceBreaks = entries.some(({ quote, offer }) => quote.price_breaks?.length || offer?.applied_price_break);
    const t = table(parent, `${label} — latest supplier observations`,
      ["Offer", "Observed (UTC)", "Valid through (UTC)", "Admission", "Order quantity", `Merchandise cost (${scope.currency})`, "Source continuous-cut limit",
        ...(hasPriceBreaks ? ["Applied source price"] : [])]);
    for (const { quote: q, offer, excluded } of entries) {
      const expiry = [q.valid_through_at, q.valid_through ? `${q.valid_through} (date limit)` : null].filter(Boolean).join("; ");
      const quantity = offer?.order_quantity ?? excluded?.required_order_quantity;
      const continuity = q.maximum_continuous_quantity == null ? "Not reported" :
        `${metric(q.maximum_continuous_quantity)} ${q.unit}` +
        (offer?.within_observed_continuous_limit === true ? "; within observed limit" : "");
      const tier = offer?.applied_price_break;
      const appliedPrice = excluded ? "Not applied: excluded" : tier ?
        `From ${metric(tier.minimum_quantity)} ${q.unit}: ${metric(tier.price)} ${scope.currency} per ${metric(q.quantity)} ${q.unit}` +
          (tier.sku == null ? "" : `; SKU ${tier.sku}`) : "Base quote";
      cells(t, [q.offer_id, q.observed_at || `${q.observed_on} (date only)`, expiry || "Not reported",
        excluded ? `Excluded: ${excluded.reason.replaceAll("_", " ")}` : "Eligible",
        typeof quantity === "number" ? `${metric(quantity)} ${q.unit}` : "Unknown", metric(offer?.order_cost), continuity,
        ...(hasPriceBreaks ? [appliedPrice] : [])]);
    }
    if (!entries.length) cells(t, ["No observation in the requested market at this time", "Unknown", "Unknown", "No eligible offer", "Unknown", "Unknown", "Not reported"]);
    detail(parent, `${label}: selected order, source evidence and stock exclusions`, row);
  }
  return { complete_offer_coverage: r.complete_offer_coverage,
    complete_observed_quantity_coverage: r.complete_observed_quantity_coverage, currency: r.currency,
    complete_continuous_length_limit_coverage: r.complete_continuous_length_limit_coverage,
    least_observed_independent_order_total: r.least_observed_independent_order_total, limits: r.limits };
}
function splitProcurementResult(parent, r, label = "Whole-marker supplier allocation") {
  const summary = table(parent, label, ["Complete offer coverage", "Selected complete cost", "Proven least cost",
    "Search complete", "Budget exhausted", "Optimality proven", "Search nodes", "Quote evaluations"]);
  const cost = value => typeof value === "number" ? `${metric(value)} ${r.currency}` : "Unknown";
  cells(summary, [r.complete_offer_coverage ? "Yes" : "No complete allocation found",
    cost(r.selected_observed_order_total), cost(r.least_observed_independent_order_total),
    String(r.search_complete), String(r.budget_exhausted), String(r.order_allocation_optimality_proven),
    metric(r.search_nodes), metric(r.quote_evaluations)]);
  const note = document.createElement("p");
  note.textContent = "Each marker stays whole and is assigned once. Minimum quantities, increments and observed capacity apply once to each selected supplier order. " +
    "A complete feasible allocation remains usable when the work limit prevents proof of the least cost; no partial allocation is priced as a complete job. " +
    "Only source-locked offers for the exact material revision are considered. Requested cuts and dated stock observations do not reserve stock or guarantee fulfillment.";
  parent.append(note);
  for (const row of r.material_orders || []) {
    const allocation = row.allocation, selected = allocation?.selected_orders;
    const title = `${label}: material order ${row.material_order_index + 1}`;
    const t = table(parent, title, ["Supplier / offer", "Assigned markers", "Required stock (m²)", "Rounded order quantity",
      `Selected cost (${r.currency})`, "Observed available quantity", "Longest marker (m)", "Continuous-cut limit", "Order SKU / price tier"]);
    for (const order of selected || []) {
      const offer = order.offer, q = offer.quote;
      const tier = offer.applied_price_break;
      const orderSku = (tier?.sku ?? q.sku ?? "Not reported") +
        (tier ? `; tier from ${metric(tier.minimum_quantity)} ${q.unit}` : "");
      const continuity = q.maximum_continuous_quantity == null ? "Not reported" :
        `${metric(q.maximum_continuous_quantity)} ${q.unit}` +
        (offer.within_observed_continuous_limit === true ? "; within observed limit" : "");
      cells(t, [`${q.supplier || "Supplier not named"} / ${q.offer_id}`, order.roll_indices.map(i => i + 1).join(", "),
        metric(order.required_stock_area_m2), `${metric(offer.order_quantity)} ${q.unit}`, metric(offer.order_cost),
        q.available_quantity == null ? "Not reported" : `${metric(q.available_quantity)} ${q.unit}`,
        metric(order.required_continuous_length_m), continuity, orderSku]);
    }
    if (!selected?.length) cells(t, [allocation?.search_complete ? "No feasible allocation among admitted offers" :
      "No complete allocation found within the work limit", "Unassigned", "Unknown", "Unknown", "Unknown", "Unknown", "Unknown", "Unknown", "Unknown"]);
    const status = document.createElement("p");
    status.textContent = `Markers ${(row.roll_indices || []).map(i => i + 1).join(", ")}; ` +
      `total required length ${metric(row.required_length_m)} m. ` +
      (allocation?.optimality_proven ? "Least cost proved for these whole markers and admitted offers. " :
        "Least cost has not been proved. ") +
      (allocation?.budget_exhausted ? "Search reached its declared work limit. " : "") +
      `Candidate offers: ${(allocation?.candidate_offer_ids || []).join(", ") || "None"}.`;
    parent.append(status);
    detail(parent, `${title}: selected orders, market scopes, source evidence and search result`, row);
  }
  detail(parent, `${label}: dated market and retained quote book`, { market: r.market, quotes: r.quotes });
  return { complete_offer_coverage: r.complete_offer_coverage,
    complete_observed_quantity_coverage: r.complete_observed_quantity_coverage,
    complete_continuous_length_limit_coverage: r.complete_continuous_length_limit_coverage, currency: r.currency,
    selected_observed_order_total: r.selected_observed_order_total,
    least_observed_independent_order_total: r.least_observed_independent_order_total,
    order_allocation_optimality_proven: r.order_allocation_optimality_proven,
    search_complete: r.search_complete, budget_exhausted: r.budget_exhausted,
    search_nodes: r.search_nodes, quote_evaluations: r.quote_evaluations, limits: r.limits };
}
function screening(parent, r) {
  const screen = parent === sections.get("screen").comparison ? sections.get("screen") : null;
  if (screen) screen.study = r;
  const properties = [...new Set(r.alternatives.flatMap(row => Object.keys(row.readings)))].sort();
  const t = table(parent, "Scalar-property screening only — not garment-level ranking", ["Alternative", "Admission", "Dominated by", ...properties]);
  for (const row of r.alternatives) {
    cells(t, [row.key, row.eligible ? "Eligible" : `Excluded: ${row.exclusions.map(x => x.message).join("; ")}`,
      row.dominated_by.length ? row.dominated_by.join(", ") : "None reported", ...properties.map(key => {
        const q = row.readings[key];
        return q ? `${metric(q.value)} ${q.unit}; ${q.bounds ? `[${q.bounds.map(metric).join(", ")}] reported bounds` : "bounds not reported"}` : "Unknown";
      })]);
    detail(parent, `${row.key}: observations, protocols and frozen source (display only)`, {
      material_id: row.material_id, readings: row.readings, exclusions: row.exclusions, selection: row.selection });
    const selection = screen ? screenedSelection(row) : null;
    if (selection !== null) {
      const actions = document.createElement("div"); actions.className = "study-choice";
      const inspect = document.createElement("button"); inspect.type = "button";
      inspect.textContent = `Inspect ${row.key} source`;
      inspect.onclick = () => {
        if (!ready || pending || screen.study !== r || !screen.adoptions.includes(inspect)) return;
        invalidateThermalSelection(); resetOriginSource(); ++selectionRead; preparedBy = null; inspected = null;
        $("detail").textContent = ""; $("capabilities").replaceChildren();
        $("selectionFile").value = ""; $("selection").value = selection;
        execute("inspect");
      };
      actions.append(inspect); screen.adoptions.push(inspect);
      if (row.eligible === true) {
        const add = document.createElement("button"); add.type = "button";
        add.textContent = `Add ${row.key} to comparisons`; add.screenSelection = selection;
        add.onclick = () => {
          if (!ready || pending || screen.study !== r || !screen.adoptions.includes(add)) return;
          try { addStudySelection(selection, row.key); } catch (e) { error(String(e.message || e)); }
        };
        actions.append(add); screen.adoptions.push(add);
      }
      link("screen", actions, { name: `screened-material-${r.alternatives.indexOf(row) + 1}.json`, text: selection, mime: "application/json" });
      parent.append(actions);
    }
  }
}
function screenedSelection(row) {
  if (typeof row.selection_json !== "string" || !row.selection_json.trim()) return null;
  try {
    const selection = JSON.parse(row.selection_json);
    if (selection.id !== row.material_id || selection.record?.id !== selection.id ||
        !/^[0-9a-f]{64}$/.test(selection.expected_sha256) || typeof selection.allow_estimates !== "boolean" ||
        row.selection?.expected_sha256 !== selection.expected_sha256 || row.selection?.id !== selection.id ||
        row.selection?.allow_estimates !== selection.allow_estimates) return null;
    return row.selection_json;
  } catch { return null; }
}
function metricUsesBounds(policy, name, region = null) {
  if (region != null) return false;
  return (policy?.basis === "reported_bounds" && policy.objectives.some(o => o.metric === name && o.region == null)) ||
    (policy?.constraints || []).some(c => c.metric === name && c.region == null && (c.basis ?? policy.basis) === "reported_bounds");
}
function objectiveComparison(parent, r) {
  const motionQualified = r.motion_required === true;
  const reportedBounds = r.policy.basis === "reported_bounds";
  const anyBounds = reportedBounds || r.policy.constraints.some(c => c.basis === "reported_bounds");
  const note = document.createElement("p");
  note.textContent = `Computed ${r.policy.basis} frontier: ${r.frontier.length ? r.frontier.join(", ") : "No eligible non-dominated alternatives"}. ` +
    (r.policy.allow_mixed_protocols ? "Mixed source protocols explicitly admitted. " : "Reported input protocols must match. ") +
    "Each constraint uses its explicit basis or inherits the objective basis. Nominal constraints retain nominal admission. " +
    (anyBounds ? "Requested reported-range decisions use complete source-reported ranges: mass at fixed authored geometry and inventory, " +
      "constant steady dry heat at fixed geometry, reservoirs, films and interfaces, " +
      "and vapor potential at fixed geometry, boundaries and retained sampling. " +
      "Final cumulative finite-water ranges, when requested, additionally hold the declared initial liquid and supply fixed. " +
      "Conditional on these inputs and evaluated alternatives; no general scenario uncertainty, confidence level, empirical fit or global optimum claim." :
      "Conditional on these inputs and evaluated alternatives; no propagated uncertainty, empirical fit or global optimum claim.");
  parent.append(note);
  const scope = document.createElement("p");
  scope.textContent = motionQualified ?
    "Motion-qualified comparison: a complete admitted trajectory is required. Each declared motion heat objective also requires its complete thermal history. " +
      "Initial static objectives retain their initial-frame meaning; signed energy uses the requested sheet or body-coverage domain." :
    "This comparison does not require motion completion. Static drape or heat objectives, when requested, describe the initial state. " +
      "Any separately requested motion or transient heat must be inspected in its own result.";
  parent.append(scope);
  const objectives = r.policy.objectives;
  const constraints = r.policy.constraints.filter(c =>
    !objectives.some(o => o.metric === c.metric && (o.region ?? null) === (c.region ?? null)));
  const metrics = [...objectives, ...constraints];
  const wetFilmLabels = {
    motion_wet_film_evaporated_mass_kg: "Modeled covered evaporation",
    motion_wet_film_remaining_liquid_mass_kg: "Remaining body liquid",
    motion_wet_film_unmet_demand_mass_kg: "Unmet covered vapor demand",
    motion_wet_film_supplied_mass_kg: "Declared supplied body water",
    motion_wet_film_body_reservoir_latent_energy_j: "Prescribed-body latent energy"
  };
  const threadLabels = {
    thread_required_length_m: "Required thread length",
    thread_required_mass_kg: "Consumed thread mass",
    thread_observed_order_cost: "Complete thread order cost",
    cut_and_sew_selected_order_cost: "Complete fabric + thread order cost"
  };
  const cuttingLabels = {};
  for (const [prefix, scope] of [["cutting", "Roll"], ["finite_stock", "Finite stock"], ["cutting_job", "Complete cutting job"]]) {
    cuttingLabels[`${prefix}_modeled_path_seconds`] = `${scope} modeled knife time`;
    cuttingLabels[`${prefix}_cut_length_m`] = `${scope} cut length`;
    cuttingLabels[`${prefix}_raised_travel_length_m`] = `${scope} raised travel`;
  }
  const contactLabels = {
    body_contact_resultant_n: "Initial body-contact resultant",
    body_contact_sum_vertex_force_n: "Initial sum of nodal body-contact force magnitudes",
    max_body_contact_vertex_force_n: "Initial maximum nodal body-contact force",
    motion_peak_body_contact_resultant_n: "Motion peak body-contact resultant",
    motion_peak_body_contact_sum_vertex_force_n: "Motion peak sum of nodal body-contact force magnitudes",
    motion_max_body_contact_vertex_force_n: "Motion maximum nodal body-contact force"
  };
  const textileWaterLabels = {
    textile_water_evaporated_mass_kg: "Evaporated textile water",
    textile_water_remaining_mass_kg: "Remaining textile liquid",
    textile_water_supplied_mass_kg: "Supplied textile liquid",
    textile_water_requested_supply_mass_kg: "Requested liquid delivery",
    textile_water_unmet_supply_mass_kg: "Unmet liquid delivery",
    textile_water_remaining_supply_mass_kg: "Remaining donor liquid",
    textile_water_condensed_mass_kg: "Condensed textile water",
    textile_water_drained_mass_kg: "Drained textile water",
    textile_water_latent_energy_j: "Textile evaporation latent energy",
    textile_water_condensation_latent_energy_j: "Textile condensation latent release",
    textile_water_final_vapor_pressure_pa: "Final finite-reservoir vapor pressure",
    textile_water_min_sample_vapor_pressure_pa: "Minimum sampled finite-reservoir vapor pressure",
    textile_water_max_sample_vapor_pressure_pa: "Maximum sampled finite-reservoir vapor pressure",
    textile_water_remaining_vapor_mass_kg: "Remaining finite-reservoir vapor",
    textile_water_isothermal_heat_removed_j: "Finite-reservoir isothermal heat removed",
    textile_water_ambient_vapor_inflow_mass_kg: "Incoming ambient vapor",
    textile_water_ambient_vapor_outflow_mass_kg: "Outgoing reservoir vapor",
    textile_water_final_inertial_mass_kg: "Final wet-cloth inertial mass",
    textile_water_max_sample_inertial_mass_kg: "Maximum sampled wet-cloth inertial mass",
    textile_water_mixing_dissipation_j: "Incoming mixing loss",
    textile_water_outgoing_separation_work_j: "Outgoing separation work"
  };
  const strainLabels = {};
  for (const [prefix, scope] of [["", "Initial"], ["motion_", "Motion"]]) {
    for (const [axis, label] of [["warp", "warp E11"], ["weft", "weft E22"], ["engineering_shear", "shear 2E12"]]) {
      strainLabels[`${prefix}min_${axis}_green_strain`] = `${scope} minimum ${label}`;
      strainLabels[`${prefix}max_${axis}_green_strain`] = `${scope} maximum ${label}`;
    }
  }
  if (metrics.some(o => Object.hasOwn(strainLabels, o.metric)) ||
      r.policy.required_consumers?.some(name => ["material_strain", "motion_material_strain"].includes(name))) {
    const strain = document.createElement("p");
    strain.textContent = "Material-direction objectives use signed, dimensionless Green strains in the retained warp and weft frame. " +
      "The requested instances define the spatial scope; motion extrema include the initial state and every accepted sample. " +
      "Inclusive constraints are declared design requirements. They do not establish fabric rupture limits, continuous-time bounds, wearer comfort or measured fit.";
    parent.append(strain);
  }
  if (metrics.some(o => Object.hasOwn(contactLabels, o.metric)) ||
      r.policy.required_consumers?.some(name => ["contact_loads", "motion_contact_loads"].includes(name))) {
    const contact = document.createElement("p");
    contact.textContent = "Body-contact objectives use normal barrier forces in newtons over the selected garment vertices. " +
      "Shared seam vertices count once, and opposite forces can cancel in a resultant. Nodal maxima depend on mesh resolution. " +
      "Summed nodal magnitudes retain opposing vertex loads and also depend on mesh and contact policy. " +
      "Motion extrema cover the initial state and every accepted sample; these declared limits do not establish contact pressure, friction loads, comfort or measured fit.";
    parent.append(contact);
  }
  if (metrics.some(o => Object.hasOwn(textileWaterLabels, o.metric))) {
    const textileWater = document.createElement("p");
    textileWater.textContent = "Textile water objectives use the complete admitted coupled temperature history. " +
      "The Rust comparison checks exact material and geometry ownership, canonical vapor paths, initial and supplied water inventory, incoming sensible heat and the combined sensible/latent energy balance. " +
      "These nominal quantities account for textile-owned liquid; body-reservoir water has separate objectives. " +
      "Source uncertainty, physical garment validation and a globally optimal design are not established.";
    parent.append(textileWater);
  }
  if (metrics.some(o => ["textile_water_final_vapor_pressure_pa", "textile_water_min_sample_vapor_pressure_pa",
    "textile_water_max_sample_vapor_pressure_pa", "textile_water_remaining_vapor_mass_kg",
    "textile_water_isothermal_heat_removed_j"].includes(o.metric))) {
    const reservoir = document.createElement("p");
    reservoir.textContent = "Finite-vapor criteria require an admitted textile-water /5 reservoir in the same case. " +
      "Pressure extrema include the initial reservoir and retained mechanical endpoints, without continuous-time or substep bounds. " +
      "Isothermal heat removed is signed: positive removes heat from the reservoir; negative supplies heat to hold its declared temperature. " +
      "A missing reservoir leaves these readings unavailable.";
    parent.append(reservoir);
  }
  if (metrics.some(o => ["textile_water_requested_supply_mass_kg", "textile_water_unmet_supply_mass_kg",
    "textile_water_remaining_supply_mass_kg"].includes(o.metric))) {
    const donor = document.createElement("p");
    donor.textContent = "Finite liquid-source criteria keep requested delivery, post-exhaustion shortfall and remaining donor stock separate from liquid retained on the textile. " +
      "Demand continues over the complete accepted history after stock runs out. A missing finite donor or older receipts without demand leave the corresponding readings unavailable.";
    parent.append(donor);
  }
  if (metrics.some(o => ["textile_water_ambient_vapor_inflow_mass_kg", "textile_water_ambient_vapor_outflow_mass_kg"].includes(o.metric))) {
    const ambient = document.createElement("p");
    ambient.textContent = "Ambient vapor criteria retain cumulative incoming and outgoing transfer separately through the independently qualified constant or interval boundary. " +
      "A sealed finite reservoir leaves these readings unavailable; an admitted zero-conductance boundary can report zero transfer.";
    parent.append(ambient);
  }
  if (metrics.some(o => ["textile_water_final_inertial_mass_kg", "textile_water_max_sample_inertial_mass_kg"].includes(o.metric))) {
    const wetMass = document.createElement("p");
    wetMass.textContent = "Wet-cloth mass includes the modeled substrate, attached masses and retained liquid from the admitted mechanical coupling. " +
      "The sampled maximum includes the initial state and every retained motion endpoint; it is not a continuous-time bound. " +
      "Omitted garment parts are not counted, so this does not replace a complete assembly inventory.";
    parent.append(wetMass);
  }
  if (metrics.some(o => ["textile_water_mixing_dissipation_j", "textile_water_outgoing_separation_work_j"].includes(o.metric))) {
    const work = document.createElement("p");
    work.textContent = "Mixing loss and separation work are cumulative mechanical energies over the motion. " +
      "The heat balance excludes both. A model that omits a term leaves that reading unknown.";
    parent.append(work);
  }
  if (metrics.some(o => Object.hasOwn(threadLabels, o.metric)) ||
      r.policy.required_consumers?.some(name => ["sewing_consumables", "sewing_purchasing", "cut_and_sew_purchasing"].includes(name))) {
    const thread = document.createElement("p");
    thread.textContent = "Thread comparison uses the selected sewing plan's complete, source-qualified channels and exact yarn orders. " +
      "Thread purchasing retains its own currency and dated market. A requested complete fabric + thread cost additionally requires one coherent market and quote history with distinct physical stock. " +
      "Missing channels or offers leave the corresponding complete metric unknown. Recipe selection by time does not prove a thread-cost optimum.";
    parent.append(thread);
  }
  if (metrics.some(o => Object.hasOwn(cuttingLabels, o.metric)) ||
      r.policy.required_consumers?.some(name => ["cutting_program", "finite_stock_program", "cutting_job_program"].includes(name))) {
    const cutting = document.createElement("p");
    cutting.textContent = "Cutting objectives use complete selected knife traversals qualified for the exact textile and machine. " +
      "Roll and finite-stock objectives retain their separate physical scope; only a complete cutting job combines its disjoint routes. " +
      "Modeled time uses each program's retained constant-speed or exact-stop acceleration model, together with lift/lower phases. " +
      "Exact-stop timing includes acceleration and deceleration at every retained vertex, including detours and requested returns. Loading, blade turning and inspection remain outside these models. " +
      "An incomplete or refused process leaves these nominal metrics unknown while independent geometry and purchasing remain available. " +
      "A complete selected traversal need not be shortest; these objectives do not establish production cycle time, physical cut quality or machine authorization.";
    parent.append(cutting);
  }
  const waterMetrics = metrics.filter(o => Object.hasOwn(wetFilmLabels, o.metric));
  if (waterMetrics.length || r.policy.required_consumers?.includes("motion_wet_film")) {
    const water = document.createElement("p");
    water.textContent = "Finite body water comparison requires complete covered motion and the exact declared film policy. " +
      "Modeled evaporation is limited by each triangle's initial liquid and prescribed supply; water is not pooled between triangles. " +
      (waterMetrics.some(o => metricUsesBounds(r.policy, o.metric)) ?
        (waterMetrics.some(o => o.metric !== "motion_wet_film_supplied_mass_kg") ?
          "Final cumulative source ranges replay low- and high-demand Ret endpoints with geometry, boundaries, initial liquid, supply and integration fixed. " +
          "Remaining liquid reverses the demand endpoint order; evaporation, unmet demand and latent energy follow low to high demand. " +
          "Missing Ret bounds exclude these bounded water metrics while retaining nominal readings. " : "") +
        "Declared supplied water, when requested, has a fixed singleton range and needs no Ret bounds. " +
        "Accepted-sample water ledgers and replay remain nominal, without per-interval water bounds. " +
        "These conditional ranges do not establish general water-state uncertainty or confidence intervals. " :
        "These nominal results do not propagate water-state uncertainty. ") +
      "Prescribed-body latent energy does not include textile-temperature feedback or establish wearer cooling. " +
      "Neither basis describes bare-body transfer or physiological sweating.";
    parent.append(water);
  }
  const t = table(parent, "Declared computed objectives — authoritative Rust comparison", ["Alternative", "Admission", "Dominated by",
    ...metrics.map(o => `${wetFilmLabels[o.metric] || textileWaterLabels[o.metric] || strainLabels[o.metric] || contactLabels[o.metric] || threadLabels[o.metric] || cuttingLabels[o.metric] || o.metric}${o.region != null ? ` — region ${o.region}` : ""} (${o.direction || "constraint"})`)]);
  for (const row of r.alternatives) {
    cells(t, [row.key, row.eligible ? "Eligible" : `Excluded: ${row.exclusions.map(e => e.message).join("; ")}`,
      row.dominated_by.length ? row.dominated_by.join(", ") : "None reported",
      ...metrics.map(o => {
        const q = o.region != null ? row.regional_readings?.[o.region]?.[o.metric] : row.readings[o.metric];
        if (!q) return "Unknown";
        const range = q.reported_bounds ? `; reported range [${q.reported_bounds.map(metric).join(", ")}] ${q.unit}` :
          metricUsesBounds(r.policy, o.metric, o.region) ? "; reported range unknown" : "";
        return `${metric(q.value)} ${q.unit}${range}`;
      })]);
  }
  for (const pair of r.incomparable) {
    const p = document.createElement("p"); p.textContent = `${pair.alternatives.join(" / ")}: ${pair.reason}`; parent.append(p);
  }
  if (r.policy.constraints.length) {
    const limits = table(parent, "Declared constraints — basis and inclusive limits",
      ["Metric", "Basis", "Minimum", "Maximum"]);
    for (const c of r.policy.constraints) cells(limits, [c.metric + (c.region != null ? ` — region ${c.region}` : ""),
      `${c.basis ?? r.policy.basis}${c.basis ? " (explicit)" : " (inherited)"}`,
      c.minimum == null ? "None" : metric(c.minimum), c.maximum == null ? "None" : metric(c.maximum)]);
  }
  detail(parent, "Computed comparison policy, context and exclusions (display only)", r);
}
function assemblyMassComparison(parent, rows) {
  if (!rows.some(row => row.assembly_mass)) return;
  const note = document.createElement("p");
  note.textContent = "One declared pre-finishing assembly, not purchased stock or simulated cloth. All physical cut pieces and declared extras are counted. " +
    "Reported mass bounds use fixed authored geometry and inventory; they are not confidence intervals or an allowance for missing components.";
  parent.append(note);
  const t = table(parent, "Declared assembly mass — complete or unknown", ["Alternative", "Mass consumer", "All cut sheets (kg)",
    "Declared assembly (kg)", "Reported assembly bounds (kg)", "Extra inventory"]);
  for (const row of rows) {
    const report = available(row.assembly_mass), mass = report?.assembly_mass;
    cells(t, [row.key, report ? (mass?.kg == null ? "Report available; total unknown" : "Complete declared inventory") :
      row.assembly_mass ? state(row.assembly_mass) : "Not requested",
      metric(report?.sheet_mass?.kg), metric(mass?.kg),
      mass?.reported_bounds_kg ? `[${mass.reported_bounds_kg.map(metric).join(", ")}]` : "Not reported",
      report?.request?.inventory_complete === true ? "Declared complete" :
        report?.request?.inventory_complete === false ? "Incomplete" : "Unknown"]);
    detail(parent, `${row.key}: cut-piece mass, retained extras and source inventory (display only)`,
      report || { refusal: row.assembly_mass?.refusal });
  }
}
function attachedMassComparison(parent, rows, simulations) {
  if (!rows.some(row => available(simulations.get(row.key))?.drape?.attached_mass)) return;
  const note = document.createElement("p");
  note.textContent = "Source-qualified accessory groups contribute to gravity and inertia at their declared physical attachment points. " +
    "Cloth thermal storage continues to use the characterized sheet materials and reference areas.";
  parent.append(note);
  const t = table(parent, "Attached accessory mass — gravity and inertia", ["Alternative", "Drape", "Simulated cloth (kg)",
    "Attached groups (kg)", "Total inertial mass (kg)", "Mass balance residual (kg)"]);
  for (const row of rows) {
    const outcome = simulations.get(row.key), report = available(outcome)?.drape?.attached_mass;
    cells(t, [row.key, state(outcome), metric(report?.cloth_mass_kg), metric(report?.attached_mass_kg),
      metric(report?.total_inertial_mass_kg), metric(report?.mass_balance_residual_kg)]);
    detail(parent, `${row.key}: attached mass sources and welded physical targets (display only)`,
      report || { refusal: outcome?.refusal });
  }
}
function materialStrainComparison(parent, key, output, dependency, requested, moving = false) {
  if (!requested && (!output || output.status === "not_requested")) return;
  const result = available(output), label = moving ? "accepted-motion" : "initial";
  const status = document.createElement("p");
  status.textContent = `${key}: ${label} material-direction strain — ${output ? state(output) : `Unavailable: ${state(dependency)}`}. ` +
    (result ? `${metric(result.triangle_samples)} triangle evaluations; sampled duration ${metric(result.duration_s)} s.` : "");
  parent.append(status);
  if (result) {
    const t = table(parent, `${key}: ${label} material-direction strain`,
      ["Scope", "Direction", "Minimum (1)", "Minimum location", "Maximum (1)", "Maximum location"]);
    const witness = w => w ? `Triangle ${metric(w.source_triangle)}, sample ${metric(w.sample_index)} at ${metric(w.time_s)} s` : "Unknown";
    const regions = Object.entries(result.regions || {}).map(([id, values]) =>
      [`Region ${id} (${result.source?.regions?.[id]?.instance ?? "unknown instance"})`, values]);
    for (const [scope, values] of [["Selected scope", result], ...Object.entries(result.instances || {}), ...regions]) {
      ["Warp E11", "Weft E22", "Engineering shear 2E12"].forEach((axis, i) => {
        cells(t, [scope, axis, metric(values.green_strain_range?.[i]?.[0]), witness(values.minimum_witness?.[i]),
          metric(values.green_strain_range?.[i]?.[1]), witness(values.maximum_witness?.[i])]);
      });
    }
    if (regions.length) {
      const scope = table(parent, `${key}: ${label} selected material regions`,
        ["Region", "Physical instance", "Selected source triangles", "Reference area (m²)", "Flat polygon (mm)"]);
      for (const [id, region] of Object.entries(result.source?.regions || {})) {
        cells(scope, [id, region.instance, (region.source_triangles || []).join(", "), metric(region.reference_area_m2),
          (region.selector?.polygon_mm || []).map(point => point.join(", ")).join("; ")]);
      }
      const selection = document.createElement("p");
      selection.textContent = "Each region selects whole production triangles whose centroids lie in its flat-material polygon, including its boundary. " +
        "The same source triangles are followed through motion. Boundaries are not cut into triangles; unselected cloth is outside these strain summaries. " +
        "Selected scope and union comparison objectives use the disjoint union of these regions; named regional objectives and rows use each region separately.";
      parent.append(selection);
    }
    const note = document.createElement("p");
    note.textContent = "Raw material Green strain [E11, E22, 2E12] is dimensionless and retains its sign; it is not engineering extension percent. " +
      "Values use the production material frame before numerical compression or gather softening. Witnesses retain the earliest sampled extreme and its source triangle. " +
      "Characterization domains describe supported material observations; declared comparison limits do not establish rupture, safe strain, continuous-time bounds or physical garment fit.";
    parent.append(note);
  }
  detail(parent, `${key}: ${label} strain scope, sources and sampled witnesses (display only)`, result || {refusal: output?.refusal || dependency?.refusal});
}
function contactLoadsComparison(parent, key, output, dependency, requested, moving = false) {
  if (!requested && (!output || output.status === "not_requested")) return;
  const result = available(output), label = moving ? "accepted-motion" : "initial";
  const status = document.createElement("p");
  status.textContent = `${key}: ${label} body-contact loads — ${output ? state(output) : `Unavailable: ${state(dependency)}`}. ` +
    (result ? `${metric(result.vertex_samples)} vertex evaluations; ${metric(result.pair_evaluations)} contact-pair evaluations.` : "");
  parent.append(status);
  if (result) {
    const frames = result.frames || [];
    const witness = index => {
      const frame = frames.find(f => f.sample_index === index);
      return frame ? `Sample ${metric(frame.sample_index)} at ${metric(frame.time_s)} s` : "Unknown";
    };
    const summary = table(parent, `${key}: ${label} body-contact loads`,
      ["Peak resultant (N)", "Resultant witness", "Peak sum of nodal magnitudes (N)", "Summed-force witness", "Maximum nodal force (N)", "Nodal-force witness"]);
    cells(summary, [metric(result.peak_body_resultant_n), witness(result.peak_body_resultant_sample),
      metric(result.peak_body_sum_vertex_force_n), witness(result.peak_body_sum_vertex_force_sample),
      metric(result.max_body_vertex_force_n), witness(result.max_body_vertex_force_sample)]);
    const samples = table(parent, `${key}: ${label} sampled body-contact forces`,
      ["Sample", "Time (s)", "Resultant x (N)", "Resultant y (N)", "Resultant z (N)", "Resultant magnitude (N)", "Sum of nodal magnitudes (N)", "Maximum nodal force (N)", "Source vertex"]);
    for (const frame of frames) {
      const body = frame.body;
      cells(samples, [metric(frame.sample_index), metric(frame.time_s),
        ...[0, 1, 2].map(i => metric(body?.resultant_n?.[i])), metric(body?.resultant_magnitude_n),
        metric(body?.sum_vertex_force_n),
        metric(body?.max_vertex_force_n), metric(body?.max_force_vertex)]);
    }
    if (Object.keys(result.source?.regions || {}).length) {
      const regions = table(parent, key + ": " + label + " contact regions",
        ["Region", "Physical instance", "Source triangles", "Welded vertices", "Reference area (m²)", "Flat polygon (mm)",
          "Peak resultant (N)", "Resultant witness", "Peak nodal sum (N)", "Summed-force witness",
          "Maximum nodal force (N)", "Nodal-force witness", "Source vertex"]);
      for (const [id, region] of Object.entries(result.source.regions)) {
        const values = result.regions?.[id];
        cells(regions, [id, region.instance, (region.source_triangles || []).join(", "), (region.selected_vertices || []).join(", "),
          metric(region.reference_area_m2), (region.selector?.polygon_mm || []).map(point => point.join(", ")).join("; "),
          metric(values?.peak_body_resultant_n), witness(values?.peak_body_resultant_sample),
          metric(values?.peak_body_sum_vertex_force_n), witness(values?.peak_body_sum_vertex_force_sample),
          metric(values?.max_body_vertex_force_n), witness(values?.max_body_vertex_force_sample), metric(values?.max_force_vertex)]);
      }
      const selection = document.createElement("p");
      selection.textContent = "Regional loads follow the welded vertices of whole triangles selected in the original flat panel. " +
        "Shared vertices retain their full assembled body force in each region; regional rows are not additive. " +
        "The combined comparison scope counts each selected vertex once. Polygon boundaries do not cut triangles.";
      parent.append(selection);
    }
    const scope = document.createElement("p");
    scope.textContent = `Selected garment instances: ${Object.keys(result.source?.instances || {}).join(", ") || "Unknown"}. ` +
      "The shared vertices of sewn pieces are counted once. Summed nodal magnitudes retain opposing vertex loads that a resultant can hide. Compare sums and nodal maxima at the same mesh and contact policy. " +
      "These normal barrier forces exclude tangential friction and do not establish pressure, safe wear or continuous-time load bounds.";
    parent.append(scope);
  }
  detail(parent, `${key}: ${label} contact scope, materials and sampled force witnesses (display only)`,
    result || { refusal: output?.refusal || dependency?.refusal });
}
function transientHeatComparison(parent, key, result, dependency, policy) {
  const consumers = [["transient_surface", "Independent sheets"], ["transient_coverage", "Body coverage + exposed cloth"]]
    .filter(([name]) => policy?.[name] || result?.[name]);
  if (!consumers.length) return;
  const t = table(parent, `${key}: transient heat — complete time history or refusal`, ["Thermal domain", "Status", "Duration (s)",
    "Thermal substeps", "Final temperature range (°C)", "Net boundary energy (J)", "Textile sensible change (J)",
    "Energy residual (J)", "Signed remap residual (J)"]);
  for (const [name, label] of consumers) {
    const output = result?.[name], h = available(output), range = h?.trace?.at(-1)?.temperature_range_c;
    cells(t, [label, output ? state(output) : `Unavailable: ${state(dependency)}`, metric(h?.duration_s), metric(h?.thermal_steps),
      range ? `[${range.map(metric).join(", ")}]` : "Unknown", metric(h?.net_boundary_energy_j),
      metric(h?.physical_stored_change_j ?? h?.stored_change_j), metric(h?.balance_error_j),
      name === "transient_surface" ? "Not applicable" : metric(h?.signed_remap_residual_j)]);
    detail(parent, `${key}: ${label} temperature history, source and energy accounting (display only)`, h || { refusal: output?.refusal || dependency?.refusal });
    if (h?.initial_condition) {
      const initial = h.initial_condition;
      const retained = new Set(initial.triangle_instance || []);
      const domain = name === "transient_coverage" ? "coverage cloth" : "sheet";
      const profiles = name === "transient_surface" && initial.schema === "ftx-motion-surface-initial-condition/2";
      const temperatures = table(parent, `${key}: resolved initial dry ${domain} temperatures`,
        ["Retained instance", profiles ? "Initial cells, inside to outside (°C)" : "Initial temperature (°C)"]);
      for (const [index, instance] of (initial.instances || []).entries()) {
        if (!retained.has(index)) continue;
        cells(temperatures, [instance, profiles ?
          initial.instance_temperature_profiles_c?.[instance]?.map(metric).join(", ") || "Unknown" :
          metric(initial.instance_temperature_c?.[index])]);
      }
      const range = document.createElement("p");
      range.textContent = `Resolved initial range over retained ${name === "transient_coverage" ? "coverage cloth" : "sheets"}: ${initial.temperature_range_c ?
        `[${initial.temperature_range_c.map(metric).join(", ")}] °C` : "Unknown"}.`;
      parent.append(range);
      detail(parent, `${key}: initial temperature source and retained triangle ownership (display only)`, initial);
    }
    if (h?.prescribed_compression) {
      const compression = h.prescribed_compression;
      const regional = compression.schema === "ftx-motion-surface-compression-result/4";
      const controlled = regional || compression.schema === "ftx-motion-surface-compression-result/3";
      const finalStates = regional ? compression.final_regions : compression.final_instances;
      const initialStates = regional ? compression.initial_regions : compression.initial_instances;
      const pressure = table(parent, `${key}: ${regional ? "regional controlled compression" : controlled ? "controlled compression" : "prescribed pressure"} and retained thermal mass`,
        [...(regional ? ["Region", "Instance", "Selected triangles", "Reference area (m²)"] : ["Instance"]), "Initial pressure (Pa)", "Final pressure (Pa)", "Initial thickness (m)",
          "Final thickness (m)", "Reference mass (kg)", "Signed normal work (J)"]);
      for (const [id, final] of Object.entries(finalStates || {})) {
        const initial = initialStates?.[id];
        cells(pressure, [...(regional ? [id, final.instance || "Unknown", metric(final.source_triangles?.length), metric(final.reference_area_m2)] : [id]),
          metric(initial?.pressure_pa), metric(final.pressure_pa),
          metric(initial?.thickness_m), metric(final.thickness_m), metric(final.reference_mass_kg),
          metric(final.cumulative_normal_work_j)]);
      }
      if (regional && Object.keys(compression.remainders || {}).length) {
        const remainders = table(parent, `${key}: uncompressed original-material remainder`,
          ["Instance", "Retained triangles", "Reference area (m²)", "Reference mass (kg)", "Original material SHA-256"]);
        for (const [instance, remainder] of Object.entries(compression.remainders)) {
          cells(remainders, [instance, metric(remainder.source_triangles?.length), metric(remainder.reference_area_m2),
            metric(remainder.reference_mass_kg), remainder.material_sha256 || "Unknown"]);
        }
      }
      const joins = [];
      const controls = controlled ? table(parent, `${key}: declared compression controls and solved states`,
        ["Interval (1-based)", "Accepted sample time (s)", ...(regional ? ["Region", "Instance"] : ["Instance"]), "Control", "Prescribed pressure (Pa)",
          "Prescribed clearance (m)", "Solved pressure (Pa)", "Actual thickness (m)", "Clearance residual (m)", "Signed normal work (J)"]) : null;
      for (const update of compression.updates || []) {
        for (const [id, state] of Object.entries((regional ? update.regions : update.instances) || {})) {
          const instance = regional ? initialStates?.[id]?.instance || finalStates?.[id]?.instance || "Unknown" : id;
          const identity = regional ? [id, instance] : [instance];
          if (state.branch_change) joins.push({ update, identity, instance, join: state.branch_change });
          if (controls) {
            const control = state.control;
            cells(controls, [Number.isInteger(update.interval_index) ? String(update.interval_index + 1) : "Unknown",
              metric(update.time_s), ...identity, control?.kind === "gap" ? "Clearance" : control?.kind === "pressure" ? "Pressure" : "Unknown",
              control?.kind === "pressure" ? metric(control.pressure_pa) : "Not prescribed",
              control?.kind === "gap" ? metric(control.gap_m) : "Not prescribed",
              metric(state.pressure_pa), metric(state.thickness_m), metric(state.closure_residual_m), metric(state.normal_work_j)]);
          }
        }
      }
      if (joins.length) {
        const branches = table(parent, `${key}: acquired compression branch changes`,
          ["Interval (1-based)", "Accepted sample time (s)", ...(regional ? ["Region", "Instance"] : ["Instance"]), "Source branch", "Destination branch",
            "Direction", "Join pressure (Pa)", "Join thickness (m)", "Source", "Evidence"]);
        for (const { update, identity, instance, join } of joins) {
          const link = join.change?.transitions?.[instance], entry = join.entry_compression;
          cells(branches, [Number.isInteger(update.interval_index) ? String(update.interval_index + 1) : "Unknown",
            metric(update.time_s), ...identity, link?.conditions?.from_loading_branch || "Unknown",
            link?.conditions?.to_loading_branch || "Unknown", join.change?.entry?.direction || "Unknown",
            metric(entry?.pressure_pa), metric(entry?.thickness_m), link?.source || "Unknown", link?.evidence || "Unknown"]);
        }
      }
      const scope = document.createElement("p");
      scope.textContent = `Prescribed normal work: ${metric(compression.cumulative_normal_work_j)} J; ` +
        `converted to heat: ${metric(compression.normal_work_to_heat_j)} J. ` +
        (regional ? "Each named region has its own acquired pressure branch and thermal column on the original physical instance. " +
          "Rest-coordinate polygons select whole triangles by their centroids; triangle edges are not clipped. " +
          "The unselected remainder retains its original material without compression conditioning. " :
          "The active acquired pressure branch changes each instance's dry thickness and heat transport. ") +
        "Temperature cells and reference mass carry through the pressure changes. " +
        (joins.length ? "Each branch change retains its independent source link and joins at the preceding pressure and thickness without resetting temperature or adding heat. " : "") +
        "Normal work uses the current accepted cloth area and remains separate from thermal energy. " +
        (controlled ? "Pressure is prescribed or solved from declared clearance on the qualified source branch; neither control infers pressure from garment contact." :
          "Pressure is supplied explicitly; it is not inferred from garment contact.");
      parent.append(scope);
      detail(parent, `${key}: original compression acquisitions and complete ${controlled ? "control" : "pressure"} history (display only)`, {
        request: h.request?.prescribed_compression, result: compression });
    }
    if (name === "transient_surface" && h?.exterior_exchange) {
      const energy = h.exterior_exchange, power = h.trace?.at(-1)?.exterior_exchange;
      const paths = table(parent, `${key}: independent-sheet exterior exchange`,
        ["Boundary path", "Signed energy (J)", "Final outward power (W)"]);
      for (const [label, field] of [["Convection", "convective"], ["Radiation", "radiative"]]) {
        cells(paths, [label, metric(energy[field + "_energy_j"]), metric(power?.[field + "_heat_w"])]);
      }
      const scope = document.createElement("p");
      scope.textContent = "Positive exterior values carry heat outward; negative values supply heat. " +
        "Convection and radiation keep their separate signed thermal ledgers; normal compression work is reported separately.";
      parent.append(scope);
    }
    if (h?.outside_energy_paths) {
      const energy = h.outside_energy_paths, power = h.final_field?.outside_power_paths;
      const paths = table(parent, `${key}: outside heat paths during compressed motion`,
        ["Boundary path", "Signed energy (J)", "Final outward power (W)"]);
      for (const [label, field] of [["Covered cloth: convection", "covered_convection"],
        ["Covered cloth: radiation", "covered_radiative"], ["Exposed cloth: convection", "exposed_convection"],
        ["Exposed cloth: radiation", "exposed_radiative"], ["Covered cloth: films", "covered_film"],
        ["Exposed cloth: films", "exposed_film"], ["Bare body: films", "bare"]]) {
        if (field.endsWith("_radiative") && !Object.hasOwn(energy, field + "_j")) continue;
        cells(paths, [label, metric(energy[field + "_j"]), metric(power?.[field + "_w"])]);
      }
      const scope = document.createElement("p");
      scope.textContent = "Positive exterior values carry heat outward; negative values supply heat. " +
        "Covered and exposed cloth retain their independently qualified interval conditions. " +
        "Bare-body films remain separate from cloth exchange, and compression work is reported separately from all thermal paths.";
      parent.append(scope);
    }
    if (h?.microclimate_convection) {
      microclimateConvectionDetails(parent,
        `${key}: ${name === "transient_coverage" ? "covered cloth exterior" : "independent-sheet exterior"}`,
        h, { rowLabel: "Interval", allowSparse: true });
    }
    if (name === "transient_coverage" && h?.exposed_microclimate_convection) {
      microclimateConvectionDetails(parent, `${key}: exposed cloth exterior`, h,
        { field: "exposed_microclimate_convection", rowLabel: "Interval", allowSparse: true });
    }
    if (h?.thermal_bridges) {
      const bridges = h.thermal_bridges;
      const energy = table(parent, `${key}: seam and closure heat during motion`,
        ["Baseline inside energy (J)", "Signed bridge excess (J)", "Total inside energy (J)",
          "Baseline outside energy (J)", "Total outside energy (J)"]);
      cells(energy, [metric(bridges.baseline_inside_energy_j), metric(bridges.bridge_energy_j),
        metric(bridges.total_inside_energy_j), metric(bridges.baseline_outside_energy_j), metric(bridges.total_outside_energy_j)]);
      const scope = document.createElement("p");
      scope.textContent = "These seam and closure paths use an independently qualified zero-storage exchange law. " +
        "Their actual length and body ownership are checked at each accepted motion endpoint, with live textile temperatures and the full interval inside the source domain. " +
        "The same signed excess energy is added to the inside and outside boundary ledgers; baseline textile temperature, sensible storage and net boundary energy remain unchanged. " +
        "The ordinary inside-energy comparison objective uses the total. This model does not infer seam heat capacity or a time-dependent law from a steady measurement. " +
        "A later source or geometry failure refuses the complete affected heat history.";
      parent.append(scope);
      detail(parent, `${key}: moving bridge qualifications, geometry and signed energy history (display only)`, bridges);
    }
    if (h?.surface_water) {
      const water = h.surface_water;
      if (h.surface_water_selection) {
        const selection = h.surface_water_selection;
        const source = table(parent, `${key}: selected water qualification`,
          ["Qualification", "Source", "Evidence", "Selected request SHA-256"]);
        cells(source, [Number.isSafeInteger(selection.index) ? selection.index + 1 : "Unknown",
          water.request?.source?.reference ?? "Unknown", water.request?.evidence ?? "Unknown",
          selection.request_sha256 ?? "Unknown"]);
      }
      if (h.coupled_water_selection) {
        const selection = h.coupled_water_selection;
        const source = table(parent, `${key}: selected water and mechanics qualification`,
          ["Qualification", "Water source", "Mechanical source", "Selected pair SHA-256"]);
        cells(source, [Number.isSafeInteger(selection.index) ? selection.index + 1 : "Unknown",
          water.request?.source?.reference ?? "Unknown",
          h.mechanical_coupling?.qualification?.source?.reference ?? "Unknown",
          selection.pair_sha256 ?? "Unknown"]);
      }
      const finiteVapor = water.schema === "ftx-textile-surface-water-result/5";
      const draining = water.schema === "ftx-textile-surface-water-result/4" ||
        finiteVapor && typeof water.drained_liquid_kg === "number";
      const condensing = finiteVapor || water.schema === "ftx-textile-surface-water-result/3" ||
        draining && typeof water.condensed_liquid_kg === "number";
      const supplied = draining || condensing || water.schema === "ftx-textile-surface-water-result/2";
      const finiteSupply = water.supply_reservoir?.schema === "ftx-textile-liquid-reservoir-result/1";
      const mass = table(parent, `${key}: textile surface liquid — conserved ${condensing ? "initial, supplied and condensed" : supplied ? "initial and supplied" : "initial"} inventory`,
        ["Initial liquid (kg)", ...(supplied ? ["Supplied liquid (kg)"] : []),
          ...(condensing ? ["Condensed liquid (kg)"] : []), "Evaporated liquid (kg)",
          ...(draining ? ["Drained liquid (kg)"] : []), "Remaining liquid (kg)", "Mass residual (kg)", "Dryout events"]);
      cells(mass, [metric(water.initial_liquid_kg), ...(supplied ? [metric(water.supplied_liquid_kg)] : []),
        ...(condensing ? [metric(water.condensed_liquid_kg)] : []), metric(water.evaporated_liquid_kg),
        ...(draining ? [metric(water.drained_liquid_kg)] : []), metric(water.remaining_liquid_kg),
        metric(water.mass_balance_error_kg), metric(water.dryout_events)]);
      const energy = table(parent, `${key}: textile evaporation and sensible energy`,
        ["Latent energy (J)", "Exported vapor sensible energy (J)",
          ...(draining ? ["Exported liquid sensible energy (J)"] : []), "Liquid sensible change (J)",
          ...(supplied ? ["Incoming liquid sensible energy (J)"] : []),
          ...(condensing ? ["Condensation latent release (J)", "Incoming vapor sensible energy (J)"] : []), "Combined energy residual (J)"]);
      cells(energy, [metric(water.latent_energy_j), metric(water.exported_vapor_sensible_energy_j),
        ...(draining ? [metric(water.exported_liquid_sensible_energy_j)] : []),
        metric(water.liquid_stored_change_j), ...(supplied ? [metric(water.supplied_liquid_sensible_energy_j)] : []),
        ...(condensing ? [metric(water.condensation_latent_energy_j), metric(water.incoming_vapor_sensible_energy_j)] : []), metric(water.balance_error_j)]);
      if (finiteSupply) {
        const donor = water.supply_reservoir, source = water.request?.supply?.finite_reservoir;
        const inventory = table(parent, `${key}: finite shared liquid supply`,
          ["Initial donor liquid (kg)", "Remaining donor liquid (kg)", "Delivered to textile (kg)",
            "Mass residual (kg)", "Donor temperature (°C)", "Elapsed time (s)", "Exhaustion events"]);
        cells(inventory, [metric(donor.initial_liquid_mass_kg), metric(donor.remaining_liquid_mass_kg),
          metric(donor.supplied_liquid_mass_kg), metric(donor.mass_balance_error_kg),
          metric(donor.temperature_c), metric(donor.elapsed_seconds), metric(donor.exhaustion_events)]);
        const demand = table(parent, `${key}: complete liquid delivery demand`,
          ["Requested liquid (kg)", "Unmet delivery (kg)", "Demand residual (kg)"]);
        cells(demand, [donor.requested_liquid_mass_kg == null ? "Unavailable" : metric(donor.requested_liquid_mass_kg),
          donor.unmet_liquid_mass_kg == null ? "Unavailable" : metric(donor.unmet_liquid_mass_kg),
          donor.demand_balance_error_kg == null ? "Unavailable" : metric(donor.demand_balance_error_kg)]);
        const donorEnergy = table(parent, `${key}: finite liquid donor sensible energy`,
          ["Donor enthalpy change (J)", "Exported liquid enthalpy (J)", "Enthalpy residual (J)"]);
        cells(donorEnergy, [metric(donor.liquid_enthalpy_change_j), metric(donor.exported_liquid_enthalpy_j),
          metric(donor.enthalpy_balance_error_j)]);
        const qualification = table(parent, `${key}: finite liquid donor source`, ["Source", "Evidence", "Method"]);
        cells(qualification, [source?.source?.reference ?? "Unknown", source?.evidence ?? "Unknown",
          source?.method ?? "Unknown"]);
      }
      if (finiteVapor) {
        const vapor = water.vapor_reservoir;
        const inventory = table(parent, `${key}: finite shared vapor inventory and pressure`,
          ["Initial vapor (kg)", "Remaining vapor (kg)", vapor?.ambient_exchange ? "Net textile vapor received (kg)" : "Net vapor received (kg)", "Mass residual (kg)",
            "Initial vapor pressure (Pa)", "Vapor pressure (Pa)"]);
        cells(inventory, [metric(vapor?.initial_vapor_mass_kg), metric(vapor?.remaining_vapor_mass_kg),
          metric(vapor?.net_vapor_received_kg), metric(vapor?.mass_balance_error_kg),
          metric(vapor?.initial_vapor_pressure_pa), metric(vapor?.vapor_pressure_pa)]);
        const reservoirEnergy = table(parent, `${key}: finite vapor energy and fixed-temperature heat exchange`,
          ["Vapor enthalpy change (J)", vapor?.ambient_exchange ? "Net textile vapor enthalpy received (J)" : "Net vapor enthalpy received (J)",
            "Isothermal heat removed (J)", "Enthalpy residual (J)"]);
        cells(reservoirEnergy, [metric(vapor?.vapor_enthalpy_change_j), metric(vapor?.net_vapor_enthalpy_received_j),
          metric(vapor?.isothermal_heat_removed_j), metric(vapor?.enthalpy_balance_error_j)]);
        if (vapor?.ambient_exchange) {
          const ambient = vapor.ambient_exchange;
          const exchangeMass = table(parent, `${key}: independently qualified ambient vapor exchange`,
            ["Incoming ambient vapor (kg)", "Outgoing reservoir vapor (kg)", "Net ambient vapor received (kg)"]);
          cells(exchangeMass, [metric(ambient.incoming_vapor_mass_kg), metric(ambient.outgoing_vapor_mass_kg),
            metric(ambient.net_vapor_received_kg)]);
          const exchangeHeat = table(parent, `${key}: ambient vapor enthalpy exchange`,
            ["Incoming ambient enthalpy (J)", "Outgoing reservoir enthalpy (J)", "Net ambient enthalpy received (J)"]);
          cells(exchangeHeat, [metric(ambient.incoming_vapor_enthalpy_j), metric(ambient.outgoing_vapor_enthalpy_j),
            metric(ambient.net_vapor_enthalpy_received_j)]);
          if (ambient.schema === "ftx-textile-vapor-exchange-result/2" && Array.isArray(ambient.intervals)) {
            const boundaries = table(parent, `${key}: ambient vapor boundaries by motion interval`,
              ["Interval", "Accepted duration (s)", "Ambient pressure (Pa)", "Incoming temperature (°C)",
                "Conductance (kg/(Pa·s))", "Source"]);
            const transfers = table(parent, `${key}: ambient vapor exchange by motion interval`,
              ["Interval", "Incoming vapor (kg)", "Outgoing vapor (kg)", "Net vapor received (kg)",
                "Incoming enthalpy (J)", "Outgoing enthalpy (J)", "Net enthalpy received (J)"]);
            for (const interval of ambient.intervals) {
              const index = Number.isSafeInteger(interval?.interval) && interval.interval >= 0 ? interval.interval : null;
              const boundary = index === null ? null : water.request?.vapor_reservoir?.ambient_exchange_by_interval?.[index];
              const label = index === null ? "Unknown" : index + 1;
              cells(boundaries, [label, metric(interval?.elapsed_seconds), metric(boundary?.ambient_vapor_pressure_pa),
                metric(boundary?.ambient_temperature_c), metric(boundary?.conductance_kg_pa_s), boundary?.source?.reference ?? "Unknown"]);
              cells(transfers, [label, metric(interval?.incoming_vapor_mass_kg), metric(interval?.outgoing_vapor_mass_kg),
                metric(interval?.net_vapor_received_kg), metric(interval?.incoming_vapor_enthalpy_j),
                metric(interval?.outgoing_vapor_enthalpy_j), metric(interval?.net_vapor_enthalpy_received_j)]);
            }
          }
        }
      }
      const scope = document.createElement("p");
      scope.textContent = "This explicitly sourced free liquid shares the inner textile cell temperature. Evaporation cools that cell, " +
        "and the temperature feeds the declared vapor-pressure table. " +
        (supplied ? "Each mechanical interval has independently sourced delivery rates and incoming temperatures per instance. Supply uses reference material area, can support evaporation on a dry patch and can rewet it. " :
          "Dryout ends evaporation; the remaining interval uses the dry heat model. ") +
        (finiteSupply ? "All selected textile pieces draw from one finite liquid donor at its declared temperature. The prescribed rates are delivery demands: supply stops for every piece when that shared stock is exhausted, while evaporation and the thermal history continue. Donor liquid and enthalpy remain separate from liquid already on the textile. " : "") +
        "The combined balance includes dry-textile and liquid sensible storage, exported vapor sensible energy and latent energy, " +
        "against boundary energy plus qualified material heat" + (supplied ? " and incoming liquid sensible energy. Loading beyond the qualified cap refuses the interval. " : ". The initial-only model has zero replenishment. ") +
        (condensing ? "Independently qualified reverse vapor transfer can condense on dry or wet cloth and later re-evaporate. Condensation latent release and incoming vapor sensible enthalpy are separate energy inputs; the effective enthalpy convention remains explicit in the source policy. " : "") +
        (finiteVapor ? "All textile patches share one finite vapor inventory: evaporation raises its pressure and condensation consumes available vapor. The source explicitly fixes vapor capacitance and temperature. Isothermal heat removed is the signed heat exchange needed to hold that temperature; it is separate from textile boundary heat. No gas volume, heat capacity or body moisture source is inferred. " : "") +
        (water.vapor_reservoir?.ambient_exchange ? "The separately qualified ambient boundary exchanges vapor at the accepted reservoir pressure. Incoming vapor carries its ambient-temperature enthalpy; outgoing vapor carries the reservoir's enthalpy. Ambient and textile transfers remain separate, and both enter the fixed-temperature heat balance. " : "") +
        (water.vapor_reservoir?.ambient_exchange?.schema === "ftx-textile-vapor-exchange-result/2" ? "Each declared motion interval retains its own ambient pressure, incoming temperature, conductance and source. Vapor inventory and textile temperatures continue across boundary changes; unvisited intervals retain zero accepted duration and transfer. " : "") +
        (draining ? "Independently sourced drainage demand uses reference material area and is limited by available liquid. Drained liquid exports sensible enthalpy at the old inner-cell temperature with no latent energy; empty cloth shares available inflow proportionally between evaporation and drainage demands. No overflow or runoff law is inferred. " : "") +
        (h.mechanical_coupling?.exchange ? `Qualified supplied liquid, condensed vapor, evaporation${draining ? " and drainage" : ""} update cloth inertia and gravity after every accepted interval. ` :
          h.mechanical_coupling ? "Qualified evaporation updates cloth inertia and gravity after every accepted interval; co-moving vapor removes its own momentum without accelerating the remaining cloth. " :
          "The liquid adds no mechanical water mass. ") +
        (["ftx-coupled-liquid-mechanics-result/2", "ftx-coupled-liquid-mechanics-result/3", "ftx-coupled-liquid-mechanics-result/4", "ftx-coupled-liquid-mechanics-result/5", "ftx-coupled-liquid-mechanics-result/6"].includes(h.mechanical_coupling?.schema) ?
          "Incoming water also transfers its explicitly prescribed world-frame momentum. Inelastic mixing loss is reported separately from sensible and latent heat. " : "") +
        "It does not infer absorbed moisture, wicking, body sweat or wet material properties. Comparison admission checks the complete liquid and vapor ledger, " +
        "including exact material bindings and canonical vapor paths, before temperature, energy or textile-water objectives can qualify.";
      parent.append(scope);
      detail(parent, `${key}: textile liquid source, exact patches and canonical vapor paths (display only)`, water);
      if (h.mechanical_coupling) {
        const m = h.mechanical_coupling, exchange = m.exchange;
        const prescribed = ["ftx-coupled-liquid-mechanics-result/2", "ftx-coupled-liquid-mechanics-result/3", "ftx-coupled-liquid-mechanics-result/4", "ftx-coupled-liquid-mechanics-result/5", "ftx-coupled-liquid-mechanics-result/6"].includes(m.schema);
        const recoil = m.schema === "ftx-coupled-liquid-mechanics-result/6";
        const phaseScheduled = recoil || m.schema === "ftx-coupled-liquid-mechanics-result/5";
        const inertia = table(parent, `${key}: ${exchange ? "liquid exchange" : "evaporation"} changes moving cloth mass`,
          ["Dry cloth + accessories (kg)", "Initial water (kg)", "Remaining water (kg)", "Current inertial mass (kg)", "Mass residual (kg)"]);
        cells(inertia, [metric(m.substrate_and_attached_mass_kg), metric(m.initial_liquid_mass_kg),
          metric(m.remaining_liquid_mass_kg), metric(m.total_inertial_mass_kg), metric(m.mass_balance_residual_kg)]);
        const vector = value => Array.isArray(value) ? value.map(metric).join(", ") : "Unknown";
        if (exchange) {
          const transfer = table(parent, `${key}: ${prescribed ? "prescribed incoming" : "co-moving"} liquid transfer — separate from thermal energy`,
            ["Transfer", "Mass (kg)", "Momentum x, y, z (kg m/s)", "Kinetic energy (J)", "Gravitational energy (J)"]);
          cells(transfer, ["Initial admission", metric(m.initial_liquid_mass_kg), vector(exchange.initial_momentum_kg_m_s),
            metric(exchange.initial_kinetic_energy_j), metric(exchange.initial_gravitational_energy_j)]);
          cells(transfer, ["Incoming liquid and condensed vapor", metric(exchange.incoming_mass_kg), vector(exchange.incoming_momentum_kg_m_s),
            metric(exchange.incoming_kinetic_energy_j), metric(exchange.incoming_gravitational_energy_j)]);
          cells(transfer, [draining ? "Outgoing vapor and drained liquid" : "Outgoing vapor", metric(exchange.outgoing_mass_kg), vector(m.exported_momentum_kg_m_s),
            metric(m.exported_kinetic_energy_j), metric(m.exported_gravitational_energy_j)]);
          const residual = table(parent, `${key}: liquid exchange momentum and energy residuals`,
            ["Momentum x, y, z (kg m/s)", "Kinetic energy (J)", "Gravitational energy (J)",
              ...(prescribed ? ["Inelastic mixing loss (J)"] : []),
              ...(recoil ? ["Outgoing separation work (J)"] : [])]);
          cells(residual, [vector(m.transfer_momentum_residual_kg_m_s), metric(m.transfer_kinetic_residual_j),
            metric(m.transfer_gravitational_residual_j), ...(prescribed ? [metric(exchange.mixing_dissipation_j)] : []),
            ...(recoil ? [metric(exchange.outgoing_separation_work_j)] : [])]);
        } else {
          const transfer = table(parent, `${key}: mechanical energy carried away by vapor`,
            ["Momentum x, y, z (kg m/s)", "Kinetic energy (J)", "Gravitational energy (J)", "Kinetic transfer residual (J)"]);
          cells(transfer, [vector(m.exported_momentum_kg_m_s), metric(m.exported_kinetic_energy_j),
            metric(m.exported_gravitational_energy_j), metric(m.transfer_kinetic_residual_j)]);
        }
        const couplingScope = document.createElement("p");
        couplingScope.textContent = "Initial liquid is added co-moving after the dry drape; it is not a wet equilibrium. Each mechanical step uses its starting water mass, then accepted heat and liquid exchange update the next step. " +
          "Refine the mechanical time step to assess this first-order coupling. The thermal latent/sensible ledger remains separate from transferred bulk mechanical energy. " +
          (exchange ? (prescribed ?
            `Incoming liquid and condensed vapor use ${phaseScheduled ? "their independently scheduled" : "the prescribed"} world-frame velocities. ` +
            (recoil ? `Outgoing vapor${draining ? " and drained liquid use" : " uses"} scheduled velocities relative to the post-mixing cloth; the retained cloth recoils to conserve momentum. Inelastic mixing loss and outgoing separation work are mechanical boundary terms, separate from thermal heat. ` :
              `The outgoing vapor${draining ? " and drained liquid leave" : " leaves"} at the mixed cloth velocity. Inelastic mixing loss is separate from thermal heat. `) :
            `Incoming liquid, condensed vapor and outgoing vapor${draining ? " and drained liquid" : ""} share the local endpoint cloth velocity under the independent source qualification. `) +
            "Equal incoming and outgoing mass retain both transfer ledgers. Signed gravitational energies keep the declared world frame. These residuals check mass transfer, not the complete motion energy balance. " :
            "Supply and condensation are unsupported in this evaporation-only mode. ") +
          "A coupled heat or source-domain failure refuses the motion. " +
          (draining ? "Liquid drainage and evaporation retain separate mass totals; their combined outgoing mass carries bulk momentum and energy. " : "") +
          "Resolved fluid impact and inferred wet material properties remain unsupported.";
        parent.append(couplingScope);
        detail(parent, `${key}: ${exchange ? "liquid exchange" : "evaporation"} mechanics qualification and complete transfer ledger (display only)`, m);
      }
    }
    const channels = [
      ["plastic_dissipation_heat", "Plastic yield", "plastic_dissipation_j", "initial_plastic_dissipation_j"],
      ["relaxation_dissipation_heat", "Maxwell dashpots", "viscous_dissipation_j", "initial_viscous_dissipation_j"],
      ["bending_plastic_dissipation_heat", "Bending yield", "plastic_dissipation_j", "initial_plastic_dissipation_j"]
    ].filter(([field]) => h?.[field]);
    if (channels.length) {
      const domain = name === "transient_surface" ? "independent-sheet heat" : "coverage and exposed-cloth heat";
      const work = table(parent, `${key}: material work supplied to ${domain}`, ["Physical source", "Work since motion start (J)",
        "Supplied material heat (J)", "Unconverted work (J)", "Initial work excluded (J)"]);
      for (const [field, label, total, initial] of channels) {
        const source = h[field];
        cells(work, [label, metric(source[total]), metric(source.supplied_heat_j),
          metric(source.unconverted_dissipation_j), metric(source[initial])]);
        detail(parent, `${key}: ${label} conversion observations for ${domain} (display only)`, {
          distribution: source.distribution, temporal_distribution: source.temporal_distribution,
          material_fractions: source.material_fractions ?? null
        });
      }
      const scope = document.createElement("p");
      scope.textContent = (h.surface_water ?
        "The energy residual includes dry-textile and liquid sensible storage, exported vapor and drainage sensible energy and evaporative latent energy, minus net boundary energy, qualified source heat and declared incoming liquid/vapor sensible energy and condensation latent release. " :
        "The energy residual is physical stored change minus net boundary energy minus the sum of qualified source heat. ") +
        "Each source needs its own material conversion evidence. Work already accumulated in the initial drape, reversible storage and numerical loss are excluded. " +
        (channels.every(([field]) => h[field].distribution === "uniform_reference_thickness" && h[field].temporal_distribution === "uniform_over_accepted_interval") ?
          "Converted heat is distributed uniformly through each sheet's reference thickness and over its accepted motion interval. " :
          "Inspect the retained report for the declared heat distribution. ") +
        (name === "transient_coverage" ? "Source heat follows covered and exposed reference material; bare body receives none. " : "") +
        (channels.some(([field]) => field === "bending_plastic_dissipation_heat") ?
          "Bending work uses each source triangle's reference area; overlapping reconstruction stencils do not multiply deposited heat. " : "") +
        (h.mechanical_coupling ? "Temperature controls qualified vapor exchange, which updates mechanical mass; the material laws remain frozen within their qualified domains. " : "Temperatures do not feed back into mechanics. ") +
        "The temperature-history report retains the material fractions and their source evidence.";
      parent.append(scope);
    }
  }
  const note = document.createElement("p");
  note.textContent = (consumers.some(([name]) => available(result?.[name])?.mechanical_coupling) ?
    "Only the explicitly qualified liquid domain feeds mechanical mass; the thermal domains retain separate initial temperatures, interval films and energy totals. Do not add their energy totals. " :
    "These are separate one-way thermal models with declared initial temperatures and interval films. Do not add their energy totals. ") +
    "Remapping transfers stored heat without elapsed time; its numerical residual is not environmental heat. Bare body paths store no cloth energy. " +
    "Geometry uses accepted motion samples; smaller thermal substeps do not refine the body motion. Small energy residuals are not empirical accuracy.";
  parent.append(note);
}
// Compare recorded endpoints only. The solver separately checks the continuous
// normal along each chord, which can turn farther than its endpoint suggests.
function largestRecordedTurn(samples, triangles) {
  let best = null;
  for (const [face, [a, b, c]] of triangles.entries()) {
    let previous;
    for (const [index, sample] of samples.entries()) {
      const points = sample.positions_m, p = points[a], q = points[b], r = points[c];
      const ux = q[0] - p[0], uy = q[1] - p[1], uz = q[2] - p[2];
      const vx = r[0] - p[0], vy = r[1] - p[1], vz = r[2] - p[2];
      const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx;
      const length = Math.hypot(x, y, z);
      if (!Number.isFinite(length) || length === 0) return null;
      const normal = [x / length, y / length, z / length];
      if (previous) {
        const [x0, y0, z0] = previous, [x1, y1, z1] = normal;
        const sine = Math.hypot(y0 * z1 - z0 * y1, z0 * x1 - x0 * z1, x0 * y1 - y0 * x1);
        const angle = Math.atan2(sine, x0 * x1 + y0 * y1 + z0 * z1);
        if (!best || angle > best.angle) best = { angle, face, index };
      }
      previous = normal;
    }
  }
  return best;
}
function motionSamples(parent, key, motion) {
  const d = document.createElement("details"), title = document.createElement("summary");
  title.textContent = `${key}: inspect retained motion samples`; d.append(title); parent.append(d);
  let initialized = false;
  d.addEventListener("toggle", () => {
    if (!d.open || initialized) return;
    initialized = true;
    try {
      const accepted = motion.samples, hasInitial = motion.initial_sample != null;
      const samples = Array.isArray(accepted) && accepted.length ? (hasInitial ? [motion.initial_sample, ...accepted] : accepted) : null;
      const counts = [samples?.[0]?.body_positions_m?.length, samples?.[0]?.positions_m?.length];
      const tracks = ["body_positions_m", "positions_m"], topology = [motion.body_triangles, motion.triangles];
      if (!samples || counts.some(n => !n) || topology.some((triangles, i) =>
        !Array.isArray(triangles) || !triangles.length || triangles.some(t => !Array.isArray(t) || t.length !== 3 ||
          t.some(v => !Number.isInteger(v) || v < 0 || v >= counts[i])))) {
        throw Error("Retained body/cloth geometry is incomplete; inspect the downloaded report.");
      }
      const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
      let previous = hasInitial ? -1 : 0;
      for (const sample of samples) {
        if (!Number.isFinite(sample.time_s) || sample.time_s <= previous || (hasInitial && previous === -1 && sample.time_s !== 0)) {
          throw Error("Retained physical sample times are invalid; no intermediate motion is inferred.");
        }
        previous = sample.time_s;
        for (const [i, track] of tracks.entries()) {
          if (!Array.isArray(sample[track]) || sample[track].length !== counts[i]) {
            throw Error("Retained samples changed topology; inspect the downloaded report.");
          }
          for (const p of sample[track]) {
            if (!Array.isArray(p) || p.length !== 3 || p.some(v => !Number.isFinite(v))) {
              throw Error("Retained sample coordinates are invalid; inspect the downloaded report.");
            }
            for (let axis = 0; axis < 3; ++axis) { low[axis] = Math.min(low[axis], p[axis]); high[axis] = Math.max(high[axis], p[axis]); }
          }
        }
      }
      const span = Math.max(...high.map((v, i) => v - low[i]), 1e-6);
      if (!Number.isFinite(span)) throw Error("Retained sample coordinates exceed the display range.");
      const center = high.map((v, i) => low[i] + (v - low[i]) / 2), scale = 372 / span;
      const note = document.createElement("p"); note.className = "note";
      note.textContent = "Select a retained state at its exact physical time. " + (hasInitial ?
        "The first state precedes motion; later states are accepted solver steps. " :
        "This report retains accepted solver steps; its initial geometry was not retained. ") +
        "Grey body and teal cloth use one fixed metre scale across both views and every sample. Wireframe projections do not resolve depth.";
      const label = document.createElement("label"), slider = document.createElement("input"), stamp = document.createElement("output");
      label.textContent = "Retained sample"; slider.type = "range"; slider.min = "0"; slider.max = String(samples.length - 1);
      slider.step = "1"; slider.value = "0"; slider.ariaLabel = `${key}: retained motion sample`; label.append(slider);
      const views = document.createElement("div"); views.className = "motion-views";
      let peak;
      const contexts = ["Front · X / Z", "Side · Y / Z"].map(name => {
        const figure = document.createElement("figure"), caption = document.createElement("figcaption"), canvas = document.createElement("canvas");
        caption.textContent = name; canvas.width = 420; canvas.height = 420;
        canvas.ariaLabel = `${key}: ${name} at the selected physical sample`; canvas.textContent = canvas.ariaLabel;
        const context = canvas.getContext("2d");
        if (!context) throw Error("Canvas preview unavailable; retained sample geometry remains in the downloaded report.");
        figure.append(caption, canvas); views.append(figure); return context;
      });
      function render() {
        const index = Number(slider.value);
        if (!Number.isInteger(index) || index < 0 || index >= samples.length) return;
        const sample = samples[index];
        stamp.textContent = `${hasInitial && index === 0 ? "Initial state" :
          `Accepted step ${index + 1 - Number(hasInitial)} of ${accepted.length}`} · t = ${metric(sample.time_s)} s`;
        if (Array.isArray(motion.air_velocity_schedule_m_s) || Object.hasOwn(sample, "air_velocity_m_s")) {
          const wind = Array.isArray(sample.air_velocity_m_s) ? sample.air_velocity_m_s : [];
          stamp.textContent += ` · world wind [${[0, 1, 2].map(axis => metric(wind[axis])).join(", ")}] m/s`;
        }
        for (const [axis, ctx] of contexts.entries()) {
          ctx.clearRect(0, 0, 420, 420);
          function draw(points, triangles, color, width) {
            ctx.strokeStyle = color; ctx.lineWidth = width;
            ctx.beginPath();
            for (const triangle of triangles) {
              for (const [j, vertex] of triangle.entries()) {
                const p = points[vertex], x = 210 + (p[axis] - center[axis]) * scale, y = 210 - (p[2] - center[2]) * scale;
                if (j === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
              }
              ctx.closePath();
            }
            ctx.stroke();
          }
          draw(sample.body_positions_m, topology[0], "#a0adb2", 0.5);
          draw(sample.positions_m, topology[1], "#145b68", 1);
          if (peak?.angle > 0) draw(sample.positions_m, [topology[1][peak.face]], "#c34818", 3);
        }
      }
      d.append(note);
      if (samples.length > 1) {
        const find = document.createElement("button"), summary = document.createElement("p");
        find.type = "button"; find.textContent = "Find largest cloth turn";
        summary.role = "status";
        find.onclick = () => {
          peak ??= largestRecordedTurn(samples, topology[1]);
          if (!peak || !peak.angle) {
            summary.textContent = peak ? "No cloth triangle turned between recorded states." :
              "Cannot compare turns because a cloth triangle has no usable normal.";
            find.disabled = true;
            return;
          }
          const start = samples[peak.index - 1].time_s, end = samples[peak.index].time_s;
          summary.textContent = `The largest turn between recorded states was ${Number((peak.angle * 180 / Math.PI).toPrecision(5))}° ` +
            `from ${start} to ${end} s. The orange triangle has index ${peak.face} in the report (counting from zero). ` +
            "The cloth may turn farther within a step.";
          slider.value = String(peak.index); render();
        };
        d.append(find, summary);
      }
      slider.addEventListener("input", render); d.append(label, stamp, views); render();
    } catch (e) {
      const message = document.createElement("p"); message.textContent = e.message; d.append(message);
    }
  });
}
function wetFilmResult(parent, key, history) {
  const film = history.wet_film;
  if (!film) return;
  const totals = table(parent, `${key}: finite body water and latent energy`, ["Quantity", "Value", "Unit"]);
  for (const [label, field, unit] of [
    ["Initial body-side liquid", "starting_liquid_mass_kg", "kg"],
    ["Prescribed liquid supplied", "supplied_mass_kg", "kg"],
    ["Covered-path potential demand", "potential_evaporation_mass_kg", "kg"],
    ["Modeled evaporation from available liquid", "evaporated_mass_kg", "kg"],
    ["Unmet covered-path demand", "unmet_demand_mass_kg", "kg"],
    ["Remaining body-side liquid", "remaining_liquid_mass_kg", "kg"],
    ["Latent energy supplied by prescribed body reservoir", "body_reservoir_latent_energy_j", "J"],
    ["Liquid mass balance residual", "mass_balance_error_kg", "kg"]
  ]) cells(totals, [label, metric(film.totals?.[field]), unit]);
  const note = document.createElement("p");
  note.textContent = "Liquid belongs to the same body triangles throughout motion. Each interval uses its declared average covered-path demand and constant liquid supply; " +
    "evaporation is limited by the liquid available to each triangle. Uncovered transfer remains unknown. " +
    "The prescribed body reservoir supplies the reported latent energy. Textile temperatures, garment mass and wet-material properties are unchanged by this body-film model. " +
    "The source and model assumptions are retained below; this is not a sweat-production or wearer-comfort prediction.";
  parent.append(note);
  const samples = table(parent, `${key}: body water at accepted motion samples`, ["Time (s)", "Supplied liquid (kg)",
    "Modeled evaporation (kg)", "Unmet demand (kg)", "Remaining liquid (kg)", "Body latent energy (J)", "Mass balance residual (kg)"]);
  for (const sample of history.samples || []) {
    const water = sample.wet_film?.totals;
    cells(samples, [metric(sample.time_s), metric(water?.supplied_mass_kg), metric(water?.evaporated_mass_kg),
      metric(water?.unmet_demand_mass_kg), metric(water?.remaining_liquid_mass_kg),
      metric(water?.body_reservoir_latent_energy_j), metric(water?.mass_balance_error_kg)]);
  }
  detail(parent, `${key}: body water source, model assumptions and per-triangle ledger`, film);
}
function vaporHistoryResult(parent, key, history, statusLabel, refusal) {
  const summary = table(parent, `${key}: moving layered vapor potential`, ["History", "Duration (s)",
    "Accepted samples", "Potential energy (J)", "Potential water mass (kg)", "Integration rule"]);
  cells(summary, [statusLabel, metric(history?.duration_s),
    metric(history?.samples?.length), vaporMetric(history?.totals, "potential_energy_j"),
    vaporMetric(history?.totals, "potential_mass_kg"), history?.integration || "Unknown"]);
  const note = document.createElement("p");
  const integration = history?.integration === "right_endpoint" ?
    "The right-endpoint rule holds each accepted sample's potential flow over its preceding interval; " :
    history?.integration === "composite_trapezoid" ?
      "The composite trapezoidal rule averages each interval's retained start and end flows; " :
      "The integration rule is retained in the report; ";
  note.textContent = "Each accepted body/cloth sample recomputes the covered layer paths under the fixed declared vapor boundaries. " +
    integration + "refining motion samples can change the integral. " +
    "Uncovered body transfer remains unknown, and complete-domain comparisons require coverage at every sample. " +
    (history?.wet_film ?
      "Potential transfer and the finite body-water ledger below retain separate meanings; the latter limits modeled evaporation by the supplied liquid." :
      "These potentials do not model water supply, actual evaporation, moisture storage or cooling supplied to dry heat.");
  parent.append(note);
  vaporBoundsNote(parent, history?.totals, `${key}: moving vapor source bounds`);
  detail(parent, `${key}: moving vapor sources, sample coverage and exact replay (display only)`,
    history || { refusal });
  if (!history) return;
  const samples = table(parent, `${key}: vapor coverage at accepted motion samples`, ["Time (s)", "Interval (s)",
    "Covered body (m²)", "Uncovered body (m²)", "Unassigned reference cloth (m²)",
    "Potential power (W)", "Potential water flow (kg/s)", "Interval energy (J)", "Interval water mass (kg)"]);
  for (const sample of [history.initial, ...(history.samples || [])].filter(Boolean)) {
    const coverage = sample.result?.coverage, initial = sample.time_s === 0;
    cells(samples, [metric(sample.time_s), initial ? "Initial only" : metric(sample.dt_s),
      metric(coverage?.covered_area_m2), metric(coverage?.uncovered_area_m2), metric(coverage?.unassigned_cloth_reference_area_m2),
      vaporMetric(coverage, "covered_potential_heat_flow_w"), vaporMetric(coverage, "covered_potential_mass_flow_kg_s"),
      initial ? "Initial only" : vaporMetric(sample, "potential_energy_j"),
      initial ? "Initial only" : vaporMetric(sample, "potential_mass_kg")]);
  }
  wetFilmResult(parent, key, history);
}
function motionVaporComparison(op, parent, key, index, motion, dependency, requested, filePrefix = "") {
  const output = motion?.vapor_coverage_history;
  if (!requested?.vapor_coverage_history && !output) return;
  const history = available(output);
  vaporHistoryResult(parent, key, history, output ? state(output) : `Unavailable: ${state(dependency)}`,
    output?.refusal || dependency?.refusal);
  if (typeof history?.replay_request_json === "string") {
    const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
    link(op, actions, { name: `${filePrefix}alternative-${index + 1}-motion-vapor-coverage-replay.json`,
      text: history.replay_request_json, mime: "application/json" });
  }
}
function steadyHeatBounds(parent, label, result) {
  const steady = result?.steady;
  if (!steady || (!Object.hasOwn(steady, "reported_bounds") && !steady.bounds_unavailable?.length)) return;
  const bounds = steady.reported_bounds?.power_w;
  const t = table(parent, `${label}: steady source-reported heat range`,
    ["Signed nominal power (W)", "Signed reported power range (W)", "Range availability"]);
  cells(t, [metric(steady.power_w), bounds ? `[${bounds.map(metric).join(", ")}]` : "Unknown",
    bounds ? "Complete selected source endpoints" :
      (steady.bounds_unavailable || []).map(reason => reason.message || reason).join("; ") || "No complete source range"]);
  const note = document.createElement("p");
  note.textContent = "These conditional steady ranges retain the exact evaluated geometry, reservoir temperatures, films and fixed interfaces. " +
    "Each consumed constant material law needs complete reported resistance endpoints or thickness and conductivity endpoints. " +
    "Nominal power remains available when ranges are unsupported or incomplete. The ranges do not describe geometric uncertainty, transient heat or measured garment warmth.";
  parent.append(note);
}
function thermalBridges(parent, label, result) {
  const bridges = result?.thermal_bridges;
  if (!bridges) return;
  const totals = table(parent, `${label}: qualified seam and closure heat`,
    ["Baseline power (W)", "Seam/closure excess (W)", "Combined power (W)"]);
  cells(totals, [metric(bridges.baseline_power_w), metric(bridges.bridge_power_w), metric(bridges.total_power_w)]);
  const paths = table(parent, `${label}: current qualified paths`, ["Path", "Instance", "Current length (m)", "Excess power (W)"]);
  for (const path of bridges.paths || []) cells(paths, [path.id, path.instance, metric(path.length_m), metric(path.power_w)]);
  const note = document.createElement("p");
  note.textContent = "Combined power includes each source-qualified seam or closure excess once. " +
    "The unbridged stack remains visible as the baseline. These signed steady rates do not supply transient heat or establish measured garment warmth.";
  parent.append(note);
  detail(parent, `${label}: path qualifications, projected ownership and replay inputs (display only)`, {
    surface_model_sha256: bridges.surface_model_sha256, bridges,
    qualifications: result.request?.thermal_bridges });
}
function steadyExteriorDetails(parent, label, result) {
  const ex = result?.exterior_exchange;
  if (!ex || typeof ex !== "object") return;
  const t = table(parent, `${label}: qualified exterior convection and radiation`, ["Quantity", "Value", "Unit"]);
  cells(t, ["Convective power", metric(ex.convective_power_w), "W"]);
  cells(t, ["Radiative power", metric(ex.radiative_power_w), "W"]);
  if (Object.hasOwn(ex, "balance_residual_w")) cells(t, ["Balance residual", metric(ex.balance_residual_w), "W"]);
  if (typeof ex.bare_policy === "string" && ex.bare_policy.trim()) cells(t, ["Bare-body policy", ex.bare_policy, "—"]);
  if (!result?.microclimate_convection && typeof result?.exterior_model === "string" && result.exterior_model.trim()) {
    const note = document.createElement("p");
    note.textContent = result.exterior_model;
    parent.append(note);
  }
  detail(parent, `${label}: exterior observations and per-region exchange`, ex);
}
function microclimateConvectionDetails(parent, label, result, { field = "microclimate_convection", rowLabel = "Entry", allowSparse = false } = {}) {
  const mc = result?.[field];
  if (!mc || typeof mc !== "object") return;
  const rawEntries = Array.isArray(mc) ? mc : [mc];
  if (!rawEntries.length) return;
  if (rawEntries.some(e => e === null ? !allowSparse : (!e || typeof e !== "object" || Array.isArray(e)))) return;
  const active = rawEntries.map((entry, index) => ({ entry, index })).filter(x => x.entry !== null);
  if (!active.length) return;
  if (!allowSparse && active.length === 1) {
    const entry = active[0].entry;
    const t = table(parent, `${label}: validity-gated microclimate convection (Estimate)`, ["Quantity", "Value"]);
    cells(t, ["Correlation", entry.name || entry.correlation || "Unknown"]);
    if (entry.citation) cells(t, ["Reference", entry.citation]);
    cells(t, ["Characteristic length (m)", metric(entry.characteristic_length_m)]);
    cells(t, ["Nusselt number", metric(entry.nu)]);
    cells(t, ["Convection coefficient (W/m² K)", metric(entry.h_w_m2_k)]);
    cells(t, ["Model discrepancy allowance (fraction; not a confidence interval)", metric(entry.discrepancy_rel)]);
    for (const [key, value] of Object.entries(entry.groups || {})) cells(t, [key, metric(value)]);
    cells(t, ["Evidence status", entry.evidence || "estimate"]);
  } else {
    const t = table(parent, `${label}: validity-gated microclimate convection ${rowLabel === "Interval" ? "by interval" : "per region"} (Estimate)`,
      [rowLabel, "Correlation", "Characteristic length (m)", "Nusselt number", "h (W/m² K)", "Discrepancy allowance", "Evidence"]);
    for (const { entry, index } of active) {
      cells(t, [String(index + 1), entry.name || entry.correlation || "Unknown", metric(entry.characteristic_length_m),
        metric(entry.nu), metric(entry.h_w_m2_k), metric(entry.discrepancy_rel), entry.evidence || "estimate"]);
    }
  }
  const note = document.createElement("p");
  note.textContent = typeof result.exterior_model === "string" && result.exterior_model.trim() ?
    result.exterior_model :
    "Validity-gated moist-air Nusselt correlation convection (Evidence::Estimate; model-form discrepancy allowance retained); not a measured garment film.";
  parent.append(note);
  detail(parent, `${label}: microclimate air state, dimensionless groups and correlation receipt`, {
    exterior_model: result.exterior_model, [field]: mc });
}
function exchangeStatus(report) {
  const settled = report?.settled === true ? "Settled" : report?.settled === false ? "Unsettled" : "Settling unknown";
  const gates = Array.isArray(report?.gating) ?
    (report.gating.length ? "Gated" : "No reported gates") : "Gates unknown";
  return { settled, gates, gating: report?.gating, flags: report?.flags, scope: report?.simulation_scope };
}
function exchangeSourceNote(parent, source) {
  const note = document.createElement("p");
  note.className = "exchange-source";
  note.textContent = [source.label, source.settled, source.gates,
    ...(Array.isArray(source.flags) && source.flags.length ?
      [source.flags.length === 1 ? "1 source warning" : source.flags.length + " source warnings"] : [])].join(" · ");
  parent.append(note);
  if (source.gating?.length || source.flags?.length || source.scope) {
    detail(parent, "Source drape gates, warnings and simulation scope", source);
  }
}
const exchangeValue = n => Number.isFinite(n) ? String(Number(n.toPrecision(7))) : "Unknown";
function exchangeMap(parent, op, result) {
  const body = op === "coverage", vapor = op === "vaporSurface", map = result.request?.map;
  const points = body ? map?.body_positions_m : result.positions_m;
  const faces = body ? map?.body_triangles : result.patch_topology;
  const rows = body ? result.steady?.body : vapor ? result.patches : result.steady?.patches;
  if (!points?.length || !faces?.length || faces.length !== rows?.length) return;
  const box = document.createElement("details"), title = document.createElement("summary");
  box.className = "exchange-map";
  title.textContent = body ? "Inspect body coverage by triangle" :
    vapor ? "Inspect potential vapor heat flux by piece" : "Inspect sheet heat flux by piece";
  box.append(title); parent.append(box);
  box.addEventListener("toggle", () => {
    if (!box.open || box.children.length > 1) return;
    const canvas = document.createElement("canvas"), ctx = canvas.getContext("2d");
    const status = document.createElement("output"), view = document.createElement("select"), pick = document.createElement("input");
    const controls = document.createElement("div"), legend = document.createElement("div"), note = document.createElement("p");
    const size = 420;
    canvas.width = canvas.height = size; canvas.ariaLabel = title.textContent;
    for (const name of ["Front", "Back", "Side", "Top"]) view.add(new Option(name, name));
    pick.type = "number"; pick.step = "1"; pick.min = "0"; pick.max = String(rows.length - 1);
    for (const [text, input] of [["View", view], ["Triangle (0–" + pick.max + ")", pick]]) {
      const label = document.createElement("label"); label.textContent = text; label.append(input); controls.append(label);
    }
    note.className = "note";
    note.textContent = "Select a visible triangle or enter its zero-based index to inspect hidden layers. " +
      (body ? "Color shows the fraction covered within each body triangle. Its exact boundary is unresolved. Power includes bare area, before bridges." :
        "Positive flux points outwards. Each sheet counts independently, including hidden layers." +
        (vapor ? " Vapor transfer is a potential only." : ""));
    box.append(controls, canvas, legend, status, note);
    const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
    for (const p of points) for (let i = 0; i < 3; i++) {
      low[i] = Math.min(low[i], p[i]); high[i] = Math.max(high[i], p[i]);
    }
    const span = high.map((v, i) => v - low[i]), middle = low.map((v, i) => v + span[i] / 2);
    if (span[2] < Math.min(span[0], span[1])) view.value = "Top";
    else if (span[0] < span[1]) view.value = "Side";
    const power = r => vapor ? r.potential_heat_flow_w : r.power_w;
    const values = rows.map(r => (body ? r.covered_area_m2 : power(r)) / r.area_m2);
    const limit = body ? 1 : values.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
    if (!ctx || !Number.isFinite(limit) || !values.every(Number.isFinite)) {
      canvas.hidden = controls.hidden = true;
      status.textContent = "Map unavailable. Review the downloaded report."; return;
    }
    legend.className = body ? "area-scale" : "flux-scale";
    for (const text of body ? ["Bare", "100% covered"] : limit ?
      [exchangeValue(-limit), "0 W/m²", exchangeValue(limit)] : ["Uniform 0 W/m²"]) {
      const label = document.createElement("span"); label.textContent = text; legend.append(label);
    }
    const pixels = ctx.createImageData(size, size), ids = new Int32Array(size * size), depth = new Float64Array(size * size);
    function inspect(hit = -1) {
      ctx.putImageData(pixels, 0, 0);
      const i = pick.valueAsNumber;
      if (!Number.isInteger(i) || !rows[i]) {
        status.textContent = pick.value ? "Choose a triangle in the stated range." : "Select a triangle to read its values."; return;
      }
      const r = rows[i], value = values[i], first = ids.indexOf(i);
      const name = body ? "Body" : result.instances[result.triangle_instance[i]];
      status.textContent = [name, "Triangle " + i, exchangeValue(r.area_m2) + " m²",
        body ? exchangeValue(value * 100) + "% covered" : exchangeValue(value) + " W/m²",
        exchangeValue(power(r)) + (vapor ? " W potential" : " W"), ...(first < 0 ? ["Outside this view"] : [])].join(" · ");
      if (first < 0) return;
      // Keep pointer selections under the cursor. For keyboard entry mark a visible interior pixel.
      let at = hit;
      if (ids[hit] !== i) {
        let x = 0, y = 0, count = 0;
        for (let k = first; k >= 0; k = ids.indexOf(i, k + 1)) {
          x += k % size; y += Math.floor(k / size); count++;
        }
        at = Math.round(y / count) * size + Math.round(x / count);
        if (ids[at] !== i) at = first;
      }
      ctx.beginPath(); ctx.arc(at % size, Math.floor(at / size), 5, 0, 2 * Math.PI);
      ctx.lineWidth = 4; ctx.strokeStyle = "#fff"; ctx.stroke();
      ctx.lineWidth = 2; ctx.strokeStyle = "#172c36"; ctx.stroke();
    }
    function draw() {
      // Screen right, screen up and depth towards the observer in the z-up solver frame.
      const [x, y, z, sign] = { Front:[0,2,1,1], Back:[0,2,1,-1], Side:[1,2,0,1], Top:[0,1,2,1] }[view.value];
      const scale = (size - 24) / Math.max(span[x], span[y], Number.EPSILON);
      const projected = points.map(p => [size / 2 + sign * scale * (p[x] - middle[x]),
        size / 2 - scale * (p[y] - middle[y]), z === 1 ? -sign * p[z] : p[z]]);
      ids.fill(-1); depth.fill(-Infinity); pixels.data.fill(0);
      // Bound work even for many overlapping full-view triangles. Never display a partial mesh.
      let budget = 24_000_000;
      for (const [i, face] of faces.entries()) {
        const [a, b, c] = (body ? face : face.vertices).map(v => projected[v]);
        const bx = b[0]-a[0], by = b[1]-a[1], cx = c[0]-a[0], cy = c[1]-a[1], det = bx*cy - by*cx;
        if (!det) continue;
        const left = Math.ceil(Math.min(a[0],b[0],c[0])), right = Math.max(a[0],b[0],c[0]);
        const top = Math.ceil(Math.min(a[1],b[1],c[1])), bottom = Math.max(a[1],b[1],c[1]);
        budget -= (right-left+1)*(bottom-top+1);
        if (budget < 0) break;
        const t = limit ? values[i] / limit : 0;
        const end = body ? [14,102,94] : t < 0 ? [33,87,154] : [174,56,18];
        const color = [247,232,201].map((v,j) => v + Math.abs(t) * (end[j] - v));
        for (let v = top; v <= bottom; v++) for (let u = left; u <= right; u++) {
          const s = ((u-a[0])*cy - (v-a[1])*cx)/det, r = ((v-a[1])*bx - (u-a[0])*by)/det;
          if (s < 0 || r < 0 || s+r > 1) continue;
          const k = v*size+u, d = a[2] + s*(b[2]-a[2]) + r*(c[2]-a[2]);
          if (d <= depth[k]) continue;
          depth[k] = d; ids[k] = i; pixels.data.set(color, 4*k); pixels.data[4*k+3] = 255;
        }
      }
      canvas.hidden = legend.hidden = budget < 0 || ids.every(i => i < 0);
      if (canvas.hidden) {
        ids.fill(-1); status.textContent = budget < 0 ? "Projection too dense. Try another view." : "No visible area. Try another view.";
      } else inspect();
    }
    canvas.addEventListener("click", e => {
      const rect = canvas.getBoundingClientRect();
      const x = Math.floor((e.clientX - rect.left) * size / rect.width), y = Math.floor((e.clientY - rect.top) * size / rect.height);
      const hit = y * size + x, i = ids[hit];
      pick.value = i >= 0 ? String(i) : ""; inspect(hit);
    });
    pick.addEventListener("input", () => inspect()); view.addEventListener("change", draw); draw();
  });
}
function sheetPower(parent, result) {
  const { steady, triangle_instance: owners, instances } = result;
  if (!steady?.patches || !owners || !instances) return;
  // Patch order follows the solver triangles. Material columns can be shared by unrelated pieces.
  const pieces = instances.map(name => ({ name, area: 0, power: 0 }));
  if (owners.length !== steady.patches.length) return;
  for (const [i, patch] of steady.patches.entries()) {
    const piece = pieces[owners[i]];
    if (!piece) return;
    piece.area += patch.area_m2;
    piece.power += patch.power_w;
  }
  const t = table(parent, "Independent sheets · current cloth area", ["Piece", "Area (m²)", "Mean flux (W/m²)", "Power (W)"]);
  t.className = "sheet-power";
  const row = (name, area, power) => cells(t, [name, exchangeValue(area),
    area > 0 ? exchangeValue(power / area) : "Unknown", exchangeValue(power)]);
  for (const piece of pieces) if (piece.area > 0) row(piece.name, piece.area, piece.power);
  row("All sheets", steady.area_m2, steady.power_w);
  const note = document.createElement("p");
  note.textContent = "Positive power flows from inside to outside. Each piece counts separately, including overlaps. " +
    "Mean flux is signed power divided by current cloth area. Use a body map to evaluate coverage. The report retains unrounded values.";
  parent.append(note);
}
function coveredPower(parent, steady) {
  if (!Number.isFinite(steady?.body_area_m2) || !Number.isFinite(steady.covered_area_m2)) return;
  const t = table(parent, "Body coverage · each body area counts once", ["Quantity", "Value", "Unit"]);
  t.className = "covered-power";
  for (const [label, value, unit] of [
    ["Body area", steady.body_area_m2, "m²"], ["Covered area", steady.covered_area_m2, "m²"],
    ["Bare area", steady.body_area_m2 - steady.covered_area_m2, "m²"],
    ["Unassigned cloth at reference size", steady.unassigned_cloth_reference_area_m2, "m²"],
    ["Bare body power", steady.bare_power_w, "W"], ["Body power including bare areas, before bridges", steady.power_w, "W"]
  ]) cells(t, [label, exchangeValue(value), unit]);
}
function coverageResult(parent, result) {
  sheetPower(parent, result);
  coveredPower(parent, result.steady);
  steadyHeatBounds(parent, "Steady heat", result);
  steadyExteriorDetails(parent, "Steady exterior", result);
  microclimateConvectionDetails(parent, "Steady exterior", result);
  thermalBridges(parent, "Coverage", result);
  const { patches, columns, regions, body, ...totals } = result.steady || {};
  return { steady: totals, request_sha256: result.request_sha256, drape_steady_frame_sha256: result.drape_steady_frame_sha256,
    ...(Object.hasOwn(result, "thermal_bridges") ? { thermal_bridges: result.thermal_bridges } : {}),
    ...(Object.hasOwn(result, "microclimate_convection") ? {
      microclimate_convection: result.microclimate_convection,
      ...(typeof result.exterior_model === "string" ? { exterior_model: result.exterior_model } : {})
    } : {}),
    comfort_claim: result.comfort_claim, empirical_validation_claim: result.empirical_validation_claim };
}
function motionComparison(op, parent, rows, simulations, requested, filePrefix = "") {
  if (!requested && ![...simulations.values()].some(o => available(o)?.motion)) return;
  const note = document.createElement("p");
  note.textContent = "Motion continues the initial sewn cloth; it does not re-drape each pose. Motion enters the computed frontier through explicitly declared motion objectives or required consumers. " +
    "Endpoint steady snapshots are separate from explicitly requested transient histories. Successful motion is not a settled-garment or empirical fit claim.";
  parent.append(note);
  const t = table(parent, "Prescribed motion — complete trajectory or refusal", ["Alternative", "Motion", "Initial drape settled",
    "Duration (s)", "Accepted substeps", "Attempted substeps", "Peak absolute panel-edge strain (%)"]);
  for (const [index, row] of rows.entries()) {
    const evaluation = simulations.get(row.key), initial = available(evaluation), result = available(initial?.motion);
    cells(t, [row.key, initial ? state(initial.motion) : state(evaluation),
      initial?.drape?.settled === true ? "Yes — also review initial flags" : initial?.drape?.settled === false ? "NO — review initial state" : "Unknown",
      metric(result?.duration_s), metric(result?.samples?.length), metric(result?.trials), metric(result?.metrics?.max_absolute_edge_strain_pct)]);
    materialStrainComparison(parent, row.key, result?.material_strain, initial?.motion || evaluation,
      initial?.material_strain && initial.material_strain.status !== "not_requested", true);
    contactLoadsComparison(parent, row.key, result?.contact_loads, initial?.motion || evaluation,
      initial?.contact_loads && initial.contact_loads.status !== "not_requested", true);
    transientHeatComparison(parent, row.key, result, initial?.motion || evaluation, requested);
    motionVaporComparison(op, parent, row.key, index, result, initial?.motion || evaluation, requested, filePrefix);
    if (!result) continue;
    if (Object.hasOwn(result, "max_cloth_turn_deg")) {
      const info = document.createElement("p");
      info.textContent = `${row.key} used a cloth turn limit of ${metric(result.max_cloth_turn_deg)}° per accepted substep. ` +
        "The limit applies to each triangle throughout the step.";
      parent.append(info);
    }
    if (Object.hasOwn(result, "carry_radius_m")) {
      const info = document.createElement("p");
      info.textContent = `${row.key}: carried Newton start within ${metric(typeof result.carry_radius_m === "number" ? result.carry_radius_m * 1000 : null)} mm of the body. ` +
        "This changes only the starting guess; the mechanical solve determines cloth positions and velocities with unchanged collision and physical checks. " +
        "Both integrators use this guess; material relaxation and plasticity require Implicit Euler.";
      parent.append(info);
    }
    if (result.source_pose_sampling) {
      const sampling = result.source_pose_sampling, info = document.createElement("p");
      info.textContent = `${row.key}: ${metric(sampling.generated_segments)} intermediate source-pose segments, ` +
        `with at most ${metric(sampling.max_step_s)} s between source poses. ` +
        "Joint and root rotations generate the body surfaces; collision checks follow each short vertex path. " +
        "Authored endpoint times and thermal intervals remain unchanged.";
      parent.append(info);
      detail(parent, `${row.key}: retained source-pose sampling times and intervals (display only)`, sampling);
    }
    const translated = result.keyframes.some(endpoint => Array.isArray(endpoint.root_translation_m));
    const rotated = result.keyframes.some(endpoint => Array.isArray(endpoint.root_rotation_rad));
    const independentArms = result.keyframes.some(endpoint => endpoint.arm_pose != null);
    const elbows = result.keyframes.some(endpoint => endpoint.elbow_pose != null);
    if (elbows) {
      const info = document.createElement("p");
      info.textContent = `${row.key}: elbow flexion is measured from straight in each arm's source bend plane. ` +
        "Each endpoint is absolute; an omitted elbow pose returns both elbows to straight.";
      parent.append(info);
    }
    const legJoints = result.keyframes.some(endpoint => endpoint.leg_joint_pose != null);
    if (legJoints) {
      const info = document.createElement("p");
      info.textContent = `${row.key}: independent leg joint rotations are measured in degrees (−180 to 180) about the source rest body's +X axis ` +
        "(−hip forward, +knee back, −ankle toes up). Each endpoint is absolute; omitting both leg fields returns to standing.";
      parent.append(info);
    }
    const wind = Array.isArray(result.air_velocity_schedule_m_s) || result.keyframes.some(endpoint => Object.hasOwn(endpoint, "air_velocity_m_s"));
    if (wind) {
      const info = document.createElement("p");
      info.textContent = `${row.key}: world wind is prescribed per motion interval (+Z up). ` +
        "The initial sample retains its original drape wind. Reported wind drives mechanical drag; thermal convection retains its separate inputs.";
      parent.append(info);
    }
    const endpoints = table(parent, `${row.key}: endpoint steady snapshots — not transient heat`, ["Time (s)",
      ...(independentArms ? ["Left arm angle (degrees)", "Right arm angle (degrees)"] : ["Arm angle (degrees)"]),
      ...(elbows ? ["Left elbow flexion (degrees)", "Right elbow flexion (degrees)"] : []), "Leg posture", "Leg fraction",
      ...(legJoints ? ["Left hip (degrees)", "Left knee (degrees)", "Left ankle (degrees)",
        "Right hip (degrees)", "Right knee (degrees)", "Right ankle (degrees)"] : []),
      ...(translated ? ["Root X (m)", "Root Y (m)", "Root Z (m)"] : []),
      ...(rotated ? ["Root rotation X (rad)", "Root rotation Y (rad)", "Root rotation Z (rad)"] : []),
      ...(wind ? ["World wind X (m/s)", "World wind Y (m/s)", "World wind Z (m/s)"] : []),
      "Surface heat", "Signed surface power (W)", "Body coverage", "Signed coverage power (W)"]);
    for (const endpoint of result.keyframes) {
      cells(endpoints, [metric(endpoint.time_s),
        ...(independentArms ? [endpoint.arm_pose?.left_abduction_deg ?? endpoint.arm_abduction_deg,
          endpoint.arm_pose?.right_abduction_deg ?? endpoint.arm_abduction_deg].map(value => metric(value)) : [metric(endpoint.arm_abduction_deg)]),
        ...(elbows ? [endpoint.elbow_pose?.left_flexion_deg ?? 0,
          endpoint.elbow_pose?.right_flexion_deg ?? 0].map(value => metric(value)) : []),
        endpoint.leg_joint_pose ? "independent joints" : (endpoint.leg_pose?.posture || "standing"),
        endpoint.leg_pose ? metric(endpoint.leg_pose.fraction) : "—",
        ...(legJoints ? legJointFields.map(([, field]) =>
          endpoint.leg_joint_pose ? metric(endpoint.leg_joint_pose[field]) :
            endpoint.leg_pose ? "—" : metric(0)) : []),
        ...(translated ? (endpoint.root_translation_m ?? [0, 0, 0]).map(value => metric(value)) : []),
        ...(rotated ? (endpoint.root_rotation_rad ?? [0, 0, 0]).map(value => metric(value)) : []),
        ...(wind ? [0, 1, 2].map(axis => metric(Array.isArray(endpoint.air_velocity_m_s) ? endpoint.air_velocity_m_s[axis] : null)) : []),
        state(endpoint.surface),
        metric(available(endpoint.surface)?.steady?.power_w), state(endpoint.coverage), metric(available(endpoint.coverage)?.steady?.power_w)]);
      steadyHeatBounds(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s independent sheets`, available(endpoint.surface));
      steadyExteriorDetails(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s independent sheets`, available(endpoint.surface));
      microclimateConvectionDetails(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s independent sheets`, available(endpoint.surface));
      steadyHeatBounds(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s body coverage`, available(endpoint.coverage));
      steadyExteriorDetails(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s body coverage`, available(endpoint.coverage));
      microclimateConvectionDetails(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s body coverage`, available(endpoint.coverage));
      thermalBridges(parent, `${row.key}: endpoint ${metric(endpoint.time_s)} s`, available(endpoint.coverage));
    }
    if (result.keyframes.some(e => e.vapor_surface && e.vapor_surface.status !== "not_requested")) {
      const vapor = table(parent, `${row.key}: endpoint vapor potentials — independent sheets`,
        ["Time (s)", "Vapor transfer", "Current sheet area (m²)", "Potential heat transfer (W)", "Potential mass transfer (kg/s)"]);
      for (const endpoint of result.keyframes) {
        const transfer = available(endpoint.vapor_surface);
        cells(vapor, [metric(endpoint.time_s), state(endpoint.vapor_surface), metric(transfer?.area_m2),
          vaporMetric(transfer, "potential_heat_flow_w"), vaporMetric(transfer, "potential_mass_flow_kg_s")]);
      }
    }
    if (result.keyframes.some(e => e.vapor_coverage && e.vapor_coverage.status !== "not_requested")) {
      const note = document.createElement("p");
      note.textContent = "Layered vapor transfer follows the cloth and body at each endpoint. These are steady potential rates for covered regions; " +
        "endpoint rates are separate from the optional history integral. Neither result models sweat supply or cooling supplied to the dry heat simulation.";
      parent.append(note);
      const vapor = table(parent, `${row.key}: endpoint vapor potentials — covered layers`,
        ["Time (s)", "Vapor coverage", "Covered body (m²)", "Uncovered body (m²)",
          "Potential power (W)", "Potential water flow (kg/s)"]);
      for (const [j, endpoint] of result.keyframes.entries()) {
        const transfer = available(endpoint.vapor_coverage), coverage = transfer?.coverage;
        cells(vapor, [metric(endpoint.time_s), state(endpoint.vapor_coverage), metric(coverage?.covered_area_m2),
          metric(coverage?.uncovered_area_m2), vaporMetric(coverage, "covered_potential_heat_flow_w"),
          vaporMetric(coverage, "covered_potential_mass_flow_kg_s")]);
        detail(parent, `${row.key}: endpoint ${j + 1} vapor layers, sources and boundary conditions (display only)`,
          transfer || { refusal: endpoint.vapor_coverage?.refusal });
        if (typeof transfer?.replay_request_json === "string") {
          const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
          link(op, actions, { name: `${filePrefix}alternative-${index + 1}-motion-endpoint-${j + 1}-vapor-coverage-replay.json`,
            text: transfer.replay_request_json, mime: "application/json" });
        }
      }
    }
    detail(parent, `${row.key}: motion identities, material history and endpoint refusals (display only)`, {
      path_sha256: result.path_sha256, initial_positions_sha256: result.initial_positions_sha256,
      initial_body_collision_sha256: result.initial_body_collision_sha256, initial_drape_gating: result.initial_drape_gating,
      retained_vertex_samples: result.retained_vertex_samples, pairs_tested: result.pairs_tested,
      membrane_history: result.membrane_history, bending_history: result.bending_history,
      membrane_plasticity_history: result.membrane_plasticity_history,
      ...(Object.hasOwn(result, "max_cloth_turn_deg") ? { max_cloth_turn_deg: result.max_cloth_turn_deg } : {}),
      ...(Object.hasOwn(result, "carry_radius_m") ? { carry_radius_m: result.carry_radius_m } : {}),
      ...(Array.isArray(result.air_velocity_schedule_m_s) ? { air_velocity_schedule_m_s: result.air_velocity_schedule_m_s } : {}),
      endpoints: result.keyframes.map(e => ({ time_s: e.time_s, positions_sha256: e.positions_sha256,
        ...(Object.hasOwn(e, "air_velocity_m_s") ? { air_velocity_m_s: e.air_velocity_m_s } : {}),
        body_collision_sha256: e.body_collision_sha256, surface_refusal: e.surface?.refusal, coverage_refusal: e.coverage?.refusal,
        vapor_refusal: e.vapor_surface?.refusal, vapor_coverage_refusal: e.vapor_coverage?.refusal })),
      scope: result.scope, thermal_basis: result.thermal_basis, vapor_basis: result.vapor_basis });
    motionSamples(parent, row.key, result);
  }
}
function nappyOccupancyResult(parent, occupancy) {
  if (!occupancy) return;
  const t = table(parent, "Nappy geometry proxy — MODEL_FIT",
    ["Target seat over nappy (mm)", "Bare seat (mm)", "Occupied seat (mm)", "Occupied − target (mm)", "Supplied σ (mm)"]);
  cells(t, [metric(occupancy.target_mm), metric(occupancy.bare_seat_mm), metric(occupancy.achieved_seat_mm),
    metric(occupancy.residual_mm), occupancy.sigma_mm == null ? "Not supplied" : metric(occupancy.sigma_mm)]);
  const flags = Array.isArray(occupancy.target_source?.flags)
    ? occupancy.target_source.flags.filter(flag => typeof flag === "string") : [];
  const evidence = document.createElement("p");
  evidence.textContent = `Target evidence: ${occupancy.target_source?.primary_provenance || "Not supplied"}` +
    (flags.length ? `; ${flags.join(", ")}` : "") + ".";
  parent.append(evidence);
  const note = document.createElement("p");
  note.textContent = "Calibrated once in the fixed reference pose and reused for contact, display and movement. " +
    "Bare body parameters, model mass and fitting evidence stay unchanged. The target retains its source flags; " +
    "a chart target remains a prior. This geometry proxy supplies no nappy mass, material properties or physical-fit evidence.";
  parent.append(note);
  detail(parent, "Nappy target evidence and occupied geometry identity (display only)", occupancy);
}
function elasticHoldWindowSummary(report) {
  const hold = report?.elastic_hold_window;
  if (!hold || !Number.isInteger(hold.requested_steps) || hold.requested_steps <= 0) return null;
  const status = typeof hold.status === "string" && hold.status ? hold.status : "unknown";
  const casings = Array.isArray(report.elastic_observation_windows) ? report.elastic_observation_windows.flatMap(entry => {
    const instance = typeof entry?.instance === "string" && entry.instance ? entry.instance : null;
    const dh = entry?.declared_hold;
    if (!instance || dh?.status !== "available") return [];
    const signed = dh.signed_vertical_displacement_m, maxAbs = dh.maximum_absolute_vertical_displacement_m, speed = dh.maximum_vertex_speed_m_s;
    if (![signed, maxAbs, speed].every(v => typeof v === "number" && Number.isFinite(v * 1e3))) return [];
    return [{
      instance,
      signed_vertical_displacement_mm: signed * 1e3,
      maximum_absolute_vertical_displacement_mm: maxAbs * 1e3,
      maximum_vertex_speed_mm_s: speed * 1e3,
      ...(typeof dh.quiet_at_1_mm_s === "boolean" ? { quiet_at_1_mm_s: dh.quiet_at_1_mm_s } : {}),
    }];
  }) : [];
  return { requested_steps: hold.requested_steps, status, ...(casings.length ? { casings } : {}) };
}
function comparison(op, r, parent = sections.get(op).comparison, { skipManufacturing = false, filePrefix = "", casePolicies = {} } = {}) {
  if (op === "screen") {
    screening(parent, r);
    return { schema: r.schema, basis: r.basis, allow_mixed_protocols: r.allow_mixed_protocols,
      scalar_frontier: r.frontier, request_sha256: r.request_sha256, notes: r.notes };
  }
  if (["ftx-material-scenario-matrix-study/1", "ftx-design-scenario-matrix-study/1"].includes(r.schema)) {
    return scenarioMatrixComparison(op, parent, r);
  }
  if (r.comparison) objectiveComparison(parent, r.comparison);
  const study = r.manufacturing || r;
  if (!skipManufacturing) manufacturingComparison(op, parent, study, r.comparison, casePolicies);
  if (r.manufacturing) {
    nappyOccupancyResult(parent, r.scenario?.body_fit?.nappy_occupancy);
    const simulations = new Map(r.simulations.map(row => [row.key, row.evaluation]));
    const sim = table(parent, "Initial static-drape results — review drape flags before interpreting heat", ["Alternative", "Drape",
      "Gating clear", "Cloth mass (kg)", "Surface heat", "Signed surface power (W)", "Body coverage", "Signed coverage power (W)"]);
    for (const row of study.alternatives) {
      const outcome = simulations.get(row.key), result = available(outcome), m = result?.metrics || {};
      cells(sim, [row.key, state(outcome), m.simulation_gating_clear === true ? "Yes" :
        m.simulation_gating_clear === false ? "NO — review flags" : "Unknown", metric(m.cloth_mass_kg),
        state(result?.surface), metric(m.independent_surface_power_w), state(result?.coverage), metric(m.body_coverage_power_w)]);
      const elasticHold = elasticHoldWindowSummary(result?.drape);
      detail(parent, `${row.key}: simulation flags, identities and thermal refusals`, {
        refusal: outcome?.refusal, settled: result?.drape?.settled, flags: result?.drape?.flags,
        ...(result?.drape?.start_repair ? { start_repair: result.drape.start_repair } : {}),
        ...(elasticHold ? { elastic_hold_window: elasticHold } : {}),
        ...(result?.drape?.numerical?.time_subdivision ? { time_subdivision: result.drape.numerical.time_subdivision } : {}),
        ...(result?.drape?.membrane_history ? { membrane_history: result.drape.membrane_history } : {}),
        ...(result?.drape?.bending_history ? { bending_history: result.drape.bending_history } : {}),
        ...(result?.drape?.membrane_plasticity_history ? { membrane_plasticity_history: result.drape.membrane_plasticity_history } : {}),
        scenario_sha256: result?.scenario_sha256, body_geometry_sha256: result?.body_geometry_sha256,
        placements_sha256: result?.placements_sha256, positions_sha256: result?.positions_sha256,
        surface_refusal: result?.surface?.refusal, coverage_refusal: result?.coverage?.refusal, note: result?.note });
      steadyHeatBounds(parent, `${row.key}: initial independent sheets`, available(result?.surface));
      steadyExteriorDetails(parent, `${row.key}: initial independent sheets`, available(result?.surface));
      microclimateConvectionDetails(parent, `${row.key}: initial independent sheets`, available(result?.surface));
      steadyHeatBounds(parent, `${row.key}: initial body coverage`, available(result?.coverage));
      steadyExteriorDetails(parent, `${row.key}: initial body coverage`, available(result?.coverage));
      microclimateConvectionDetails(parent, `${row.key}: initial body coverage`, available(result?.coverage));
      thermalBridges(parent, `${row.key}: initial coverage`, available(result?.coverage));
      materialStrainComparison(parent, row.key, result?.material_strain, outcome, r.scenario?.scenario?.material_strain);
      contactLoadsComparison(parent, row.key, result?.contact_loads, outcome, r.scenario?.scenario?.contact_loads);
    }
    vaporCoverageComparison(op, parent, study.alternatives, simulations, r.scenario?.scenario?.vapor_coverage, filePrefix);
    if ([...simulations.values()].some(o => {
      const vapor = available(o)?.vapor_surface;
      return vapor && vapor.status !== "not_requested";
    })) {
      const vapor = table(parent, "Initial drape vapor potentials — independent sheets",
        ["Alternative", "Vapor transfer", "Current sheet area (m²)", "Potential heat transfer (W)", "Potential mass transfer (kg/s)"]);
      for (const row of study.alternatives) {
        const outcome = simulations.get(row.key), initial = available(outcome), transfer = available(initial?.vapor_surface);
        cells(vapor, [row.key, initial ? state(initial.vapor_surface) : state(outcome), metric(transfer?.area_m2),
          vaporMetric(transfer, "potential_heat_flow_w"), vaporMetric(transfer, "potential_mass_flow_kg_s")]);
        vaporBoundsNote(parent, transfer, `${row.key}: independent-sheet vapor bounds`);
        detail(parent, `${row.key}: vapor conditions, source columns and refusal (display only)`,
          transfer || { refusal: initial?.vapor_surface?.refusal || outcome?.refusal });
      }
    }
    attachedMassComparison(parent, study.alternatives, simulations);
    motionComparison(op, parent, study.alternatives, simulations, r.scenario?.scenario?.motion, filePrefix);
    detail(parent, "Retained body fit, scenario options and environment (display only)", r.scenario);
  }
  return { schema: r.schema, source_pattern_sha256: study.source_pattern_sha256, request_sha256: r.request_sha256,
    geometry_changed: study.geometry_changed, physical_validation_claim: study.physical_validation_claim,
    hardware_execution_authorized: study.hardware_execution_authorized, notes: study.notes,
    computed_frontier: r.comparison?.frontier ?? null,
    comparison_basis: r.comparison ? (r.comparison.policy.basis === "reported_bounds" ?
      "Complete source-reported ranges evaluated by Rust at fixed declared inputs; unresolved overlap and unknown ranges remain explicit." :
      "Declared nominal objectives evaluated by Rust; conditional Pareto set, not an empirical fit/warmth claim or global optimum.") :
      "Actual consumer results; no computed objectives requested. Unknowns are not zero, and no ranking is inferred by this page." };
}
function scenarioMatrixComparison(op, parent, r) {
  const note = document.createElement("p");
  note.textContent = "Named scenarios share the same original pattern, declared design and material alternatives, and body source. " +
    "Manufacturing is evaluated once; each case starts a fresh drape with its own conditions and optional motion. " +
    "Case decisions and physical units remain separate. No browser score or average replaces the native comparison.";
  parent.append(note);
  if (r.comparison) {
    const result = r.comparison, frontier = document.createElement("p");
    frontier.textContent = `Computed cross-case frontier: ${result.frontier.length ? result.frontier.join(", ") : "No eligible non-dominated alternatives"}. ` +
      "Admission requires every case's declared gates and limits. Review each case's retained readings and exclusions below.";
    parent.append(frontier);
    const t = table(parent, "Named scenario decisions — authoritative Rust comparison",
      ["Alternative", "Across cases", "Dominated by", "Case", "Case admission", "Retained readings"]);
    for (const row of result.alternatives) {
      for (const key of result.case_order) {
        const candidate = row.cases[key], policy = result.policies[key];
        const quantities = [...(policy?.objectives || []), ...(policy?.constraints || [])]
          .filter((q, i, all) => all.findIndex(other => other.metric === q.metric && (other.region ?? null) === (q.region ?? null)) === i);
        const readings = quantities.map(({ metric: name, region }) => {
          const label = region != null ? `${name} — region ${region}` : name;
          const q = region != null ? candidate?.regional_readings?.[region]?.[name] : candidate?.readings?.[name];
          if (!q) return `${label}: Unknown`;
          const bounds = q.reported_bounds ? `; reported range [${q.reported_bounds.map(metric).join(", ")}] ${q.unit}` :
            metricUsesBounds(policy, name, region) ? "; reported range unknown" : "";
          return `${label}: ${metric(q.value)} ${q.unit}${bounds}`;
        });
        cells(t, [row.key, row.eligible ? "Eligible" : "Excluded", row.dominated_by.length ? row.dominated_by.join(", ") : "None reported",
          key, candidate ? (candidate.eligible ? "Eligible" : `Excluded: ${candidate.exclusions.map(e => e.message).join("; ")}`) : "Unknown",
          readings.length ? readings.join(" | ") : "No declared quantities"]);
      }
    }
    for (const pair of result.incomparable) {
      const p = document.createElement("p");
      p.textContent = `${pair.alternatives.join(" / ")}: ${pair.reason} (cases: ${pair.cases.join(", ")}).`;
      parent.append(p);
    }
    detail(parent, "Cross-case policies, identities and decisions (display only)", result);
  } else {
    const unavailable = document.createElement("p");
    unavailable.textContent = "No cross-case comparison is available. Comparison policies are required for every case; " +
      "available per-case comparisons and independent outcomes remain below.";
    parent.append(unavailable);
  }
  for (const message of r.notes || []) {
    const note = document.createElement("p"); note.textContent = message; parent.append(note);
  }
  const shared = document.createElement("section"), heading = document.createElement("h4");
  heading.textContent = "Shared manufacturing — evaluated once"; shared.append(heading); parent.append(shared);
  const casePolicies = r.comparison?.policies || Object.fromEntries(r.cases
    .filter(item => item.comparison?.policy).map(item => [item.key, item.comparison.policy]));
  comparison(op, r.manufacturing, shared, { casePolicies });
  for (const [index, item] of r.cases.entries()) {
    const group = document.createElement("section"), heading = document.createElement("h4");
    heading.textContent = `Case ${index + 1}: ${item.key}`; group.append(heading); parent.append(group);
    comparison(op, { ...item, schema: r.schema === "ftx-design-scenario-matrix-study/1" ?
      "ftx-design-scenario-study/1" : "ftx-material-scenario-study/1", manufacturing: r.manufacturing }, group,
      { skipManufacturing: true, filePrefix: `case-${index + 1}-` });
    detail(group, "Case request identity (display only)", { key: item.key, request_sha256: item.request_sha256 });
  }
  return { schema: r.schema, request_sha256: r.request_sha256, source_pattern_sha256: r.manufacturing.source_pattern_sha256,
    cases: r.cases.map(item => item.key), max_evaluations: r.max_evaluations,
    planned_evaluations: r.planned_evaluations, evaluations: r.evaluations,
    computed_cross_case_frontier: r.comparison?.frontier ?? null,
    physical_validation_claim: r.manufacturing.physical_validation_claim,
    scope: "Fixed-input named cases, with their native outcomes, refusals and policies retained independently." };
}
function designTreatments(op, parent, design, prefix, label) {
  if (!Array.isArray(design?.treatments) || !design.treatments.length) return;
  const note = document.createElement("p");
  note.textContent = "These are exact intermediate treatment stages. Review final geometry, fit and material binding admission before using a design. " +
    "Completed stages can remain available for inspection if a later operation refuses.";
  parent.append(note);
  for (const stage of design.treatments) {
    const step = stage.operation_index + 1, report = stage.report;
    const heading = document.createElement("h4");
    heading.textContent = `${label}: operation ${step} — ${report.mode === "compensate" ? "Cutting compensation" : "Material treatment"}`;
    parent.append(heading);
    treatmentResult(parent, report);
    const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
    for (const [suffix, field] of [["before-pattern", "source_pattern_json"], ["after-pattern", "pattern_json"], ["request", "frozen_request_json"]]) {
      if (typeof report[field] === "string") link(op, actions, { name: `${prefix}-treatment-${step}-${suffix}.json`,
        text: report[field], mime: "application/json" });
    }
  }
}
function designComparison(op, parent, study, casePolicies = {}) {
  if (!study.alternatives.some(row => row.design)) return;
  const note = document.createElement("p");
  note.textContent = "Each pattern design starts from the original source, then applies its explicit alterations and material choices. " +
    "The baseline retains the source geometry. Cutting, sewing and requested simulations use each candidate's actual pattern. " +
    "Review alteration validation and consumer refusals before interpreting the computed comparison.";
  parent.append(note);
  const grid = study.design_search;
  if (grid) {
    if (grid.schema === "ftx-design-adaptive-search/1") {
      if (grid.request?.polling === "axis_and_joint") {
        const polling = document.createElement("p");
        polling.textContent = "The search also tries changing two or three independent variables together after individual-variable steps. " +
          "Joint trials use the same geometry, seam, fit and consumer checks and the existing unique-trial allowance. " +
          "Only native results determine which designs qualify; a bounded search can still leave feasible combinations unexplored.";
        parent.append(polling);
      }
      if (grid.request?.interpolate_fit_bands === true) {
        const interpolation = document.createElement("p");
        interpolation.textContent = "Fit-band interpolation is enabled. When two polled neighbors land on opposite sides of an authored fit band, " +
          "the search also tries one interior secant alteration toward the nominal ease using the same unique-trial allowance and geometry, " +
          "seam, fit and consumer checks. Interpolated trials do not assume linear fit response or prove feasibility elsewhere.";
        parent.append(interpolation);
      }
      const guidance = grid.consumer_guidance;
      const pareto = guidance?.pareto_frontier;
      const severalMaterials = guidance?.material_aggregation === "union_of_material_frontiers/1";
      const matrixPareto = pareto && guidance.case_aggregation === "pareto";
      const policies = matrixPareto ? (guidance.case_order || []).map(key =>
        ({ key, policy: guidance.case_policies?.[key] })) : [];
      const objectives = pareto ? guidance.objectives || [] : guidance?.objective ? [guidance.objective] : [];
      const policyFor = key => policies.find(item => item.key === key)?.policy || casePolicies[key];
      const basisText = basis => basis === "reported_bounds" ? "Source-reported ranges" :
        basis === "nominal" ? "Nominal values" : "Unknown";
      const bounded = guidance?.basis === "reported_bounds";
      const worstCase = guidance?.case_aggregation === "worst_case";
      const limitingCases = (nominal, endpoints) => nominal ?
        `; nominal limiting case: ${nominal}` + (endpoints ?
          `; lower endpoint case: ${endpoints[0]}; upper endpoint case: ${endpoints[1]}` : "") : "";
      const objectiveLabel = item => item ? `${item.metric}${item.region != null ? ` — region ${item.region}` : ""}` : "Unknown";
      const objectiveReading = (candidate, item) =>
        item?.region != null ? candidate?.regional_readings?.[item.region]?.[item.metric] : candidate?.readings?.[item?.metric];
      const readingText = (reading, needsBounds = bounded) => {
        if (!reading) return "Unknown";
        const range = reading.reported_bounds ?
          `; reported range [${reading.reported_bounds.map(metric).join(", ")}] ${reading.unit || ""}` :
          needsBounds ? "; reported range unknown" : "";
        return `${metric(reading.value)} ${reading.unit || ""}${range}`;
      };
      const formatComparisonReadings = (comparison, policyKey) => {
        const policy = policyFor(policyKey);
        const parts = Object.entries(comparison?.readings || {}).map(([key, value]) =>
          `${key}: ${readingText(value, policy ? metricUsesBounds(policy, key) :
            bounded && objectives.some(objective => objective.metric === key && objective.region == null))}`);
        for (const [region, entries] of Object.entries(comparison?.regional_readings || {})) {
          for (const [key, value] of Object.entries(entries || {})) {
            parts.push(`${key} — region ${region}: ${readingText(value, false)}`);
          }
        }
        return parts.join("; ") || "Unavailable";
      };
      if (guidance) {
        const search = table(parent, severalMaterials ? "Multi-material Pareto adaptive alteration search" :
          matrixPareto ? "Multi-case Pareto adaptive alteration search" :
          pareto ? "Pareto-guided adaptive alteration search" : "Consumer-guided adaptive alteration search", ["Fit evaluations", "Consumer probes",
          "Planned callback slots (upper bound)", "Selected geometries", "Stop reason",
          ...(pareto ? ["Evaluated nondominated trials", "Retained trials", "Omitted by capacity"] :
            [bounded ? "Retained trial" : "Best trial", bounded ? "Retained objective" : "Best objective"])]);
        const reading = guidance.best_reading;
        cells(search, [metric(grid.evaluations), metric(guidance.evaluations), metric(guidance.reserved_evaluations),
          metric(grid.selected_designs), grid.stop_reason?.replaceAll("_", " ") ?? "Unknown",
          ...(pareto ? [(pareto.evaluated_trial_keys || []).join(", ") || "None admitted",
            (pareto.retained_trial_keys || []).join(", ") || "None selected",
            (pareto.unretained_trial_keys || []).join(", ") || "None"] :
            [guidance.best_trial_key ?? "Unknown", readingText(reading) +
              (worstCase && reading ? limitingCases(guidance.best_case_key, guidance.best_reported_bound_case_keys) : "")])]);
        const objective = document.createElement("p");
        objective.textContent = (severalMaterials ? `Guidance materials: ${(guidance.material_keys || []).join(", ") || "Unknown"}. ` +
          "Each material keeps an independent frontier; polling explores their union. A design can remain useful to one material when another material is excluded. " +
          "Source protocols are compared within each material, and retained material results are reused without repeating their probes. " :
          `Guidance material: ${guidance.material_key ?? "Unknown"}. `) +
          (guidance.case_key ? `Guidance case: ${guidance.case_key}. Every declared case must admit ${severalMaterials ? "a material/design pair" : "a selected trial"}: ${(guidance.case_order || []).join(", ")}. ` : "") +
          (worstCase ? `Case aggregation: worst case. Every declared case must admit a selected trial: ${(guidance.case_order || []).join(", ")}. ` +
            (bounded ? "Reported lower and upper endpoints each retain their own limiting case; they may differ from the nominal limiting case. " : "") : "") +
          (matrixPareto ? `Guidance covers every named case: ${(guidance.case_order || []).join(", ")}. ` +
            `Every declared case must admit ${severalMaterials ? "a material/design pair" : "a selected trial"}. Each case keeps its own objectives, directions, comparison basis and source protocols. ` +
            (severalMaterials ? "Within each material, dominance requires no worse outcomes in every case and a strict improvement in at least one case. " :
              "Dominance requires no worse outcomes in every case and a strict improvement in at least one case. ") :
            pareto ? `Declared objectives: ${objectives.map(item => `${objectiveLabel(item)} (${item.direction})`).join("; ") || "Unknown"}. ` :
              `Declared objective: ${objectiveLabel(guidance.objective)} (${guidance.objective?.direction ?? "Unknown"}). `) +
          (pareto ? `Retention capacity: ${metric(pareto.retention_capacity)} geometries. ` +
            "Polling also explores incomparable admitted designs, including those omitted from the output cache. " +
            "The displayed frontier covers evaluated trials only; the retained subset is not a complete frontier or a single winner. " +
            "No weighted score is introduced. " : "") +
          (matrixPareto ? "Objective bases are declared separately for each case below. Missing required ranges cannot qualify; nominal readings do not supply missing endpoints. " :
            bounded ? "Objective basis: source-reported ranges. Bounded constraints admit the entire reported range; missing required ranges cannot qualify. " +
              (pareto ? "Range comparisons retain every declared objective and direction; incomparable ranges do not acquire a total ranking. " :
                "Search advances only when one range is strictly preferred. Overlapping, touching or equal ranges remain unresolved; retained trials do not form a total ranking. ") :
              "Objective basis: nominal values. ") +
          "Each constraint uses its explicit basis or inherits its case policy; nominal guards do not acquire uncertainty bounds. " +
          `Rust evaluates the nominated ${severalMaterials ? "materials" : "material"} with the ordinary manufacturing and requested scenario consumers. ` +
          "Existing source admission, required consumers, protocol rules and inclusive constraints govern each probe. " +
          "Callback slots are an upper bound on attempted work, not a preapproved simulation allowance; cumulative consumer budgets still apply.";
        parent.append(objective);
        if (severalMaterials) {
          const materials = table(parent, "Adaptive frontiers by guidance material",
            ["Material", "Consumer probes", "Evaluated frontier", "Retained designs", "Omitted by capacity", "First admitted source protocol"]);
          for (const item of guidance.material_frontiers || []) {
            const frontier = item.pareto_frontier || {};
            cells(materials, [item.material_key, metric(item.evaluations),
              (frontier.evaluated_trial_keys || []).join(", ") || "None admitted",
              (frontier.retained_trial_keys || []).join(", ") || "None selected",
              (frontier.unretained_trial_keys || []).join(", ") || "None", item.input_protocol_sha256 ?? "Not recorded"]);
          }
        }
        if (matrixPareto) {
          const cases = table(parent, "Adaptive guidance policies by operating case",
            ["Case", "Objective basis", "Objectives and directions", "Inclusive constraints", "Required consumers", "Protocol comparison"]);
          for (const { key, policy } of policies) {
            cells(cases, [key, basisText(policy.basis),
              policy.objectives.map(item => `${objectiveLabel(item)} (${item.direction})`).join("; "),
              (policy.constraints || []).map(item => `${objectiveLabel(item)}: minimum ${item.minimum == null ? "Unbounded" : metric(item.minimum)}; ` +
                `maximum ${item.maximum == null ? "Unbounded" : metric(item.maximum)} (${basisText(item.basis || policy.basis)})`).join("; ") || "None",
              (policy.required_consumers || []).join(", ") || "Objective consumers",
              policy.allow_mixed_protocols ? "Mixed protocols explicitly admitted" : "Matching case protocols required"]);
            detail(parent, `${key}: complete adaptive guidance policy (display only)`, policy);
          }
        }
      } else {
        const search = table(parent, "Fit-directed adaptive alteration search", ["Fit evaluations", "Passed flat gates",
          "Selected for consumers", "Stop reason", "Best maximum violation (mm)", "Best total violation (mm)"]);
        cells(search, [metric(grid.evaluations), metric(grid.qualified_designs), metric(grid.selected_designs),
          grid.stop_reason?.replaceAll("_", " ") ?? "Unknown", metric(grid.best_max_fit_band_violation_mm),
          metric(grid.best_total_fit_band_violation_mm)]);
      }
      if (grid.request?.constraint_restoration === "componentwise") {
        const restoration = document.createElement("p");
        restoration.textContent = "Constraint restoration is enabled. Before reaching an eligible design, the search may follow " +
          "seam and notch corrections that reduce at least one violation without increasing any other. " +
          "Every structural, outline, truing and measurement requirement still applies. " +
          (guidance ? "After seams and fit pass, source-qualified comparison-limit violations can guide the same search. " +
            "Minimum shortfalls and maximum excesses stay separate in their original units and each guard's declared basis. " : "") +
          "Intermediate designs remain excluded; all original seam and fit tolerances must pass before manufacturing or simulation runs. " +
          "This uses the same trial allowance and does not establish that a feasible design exists elsewhere.";
        parent.append(restoration);
      }
      if (grid.request?.interpolate_constraints === true) {
        const interpolation = document.createElement("p");
        interpolation.textContent = "Comparison-limit interpolation is enabled. Fully evaluated trial pairs may suggest an intermediate alteration " +
          "where every declared limit overlaps, retaining each material, operating case and region separately. " +
          "Every proposal is evaluated again with the actual consumers and original limits; interpolated readings never qualify a design. " +
          "These proposals share the existing unique-trial allowance and do not prove feasibility or a global optimum.";
        parent.append(interpolation);
      }
      const scope = document.createElement("p");
      scope.textContent = (guidance ?
        "Flat geometry and selected-body fit gates precede every consumer probe. The search keeps better admitted geometries while polling the declared domain; " +
        "all trials remain inspectable, including displaced candidates and failed probes. Selected geometries are then crossed with the authored material choices. " :
        "The adaptive search uses unrounded distances outside your declared fit bands to choose the next alteration values. ") +
        "Its bounds and step sizes define where it can search; the stopping reason does not prove that unvisited values are infeasible " +
        "or that a global optimum was found. Selected designs use the ordinary manufacturing and scenario consumers, and the original baseline remains visible. " +
        "Computed target compliance does not establish physical garment fit.";
      parent.append(scope);
      if (grid.request?.restart_points_mm?.length || grid.request?.domain_restarts) {
        const authored = grid.request.restart_points_mm || [];
        const generated = grid.domain_restart_points_mm || [];
        const points = [Object.fromEntries((grid.request.variables || []).map(variable => [variable.key, variable.initial_mm])),
          ...authored, ...generated];
        const starts = table(parent, "Adaptive starting points", ["Start", "Coordinates (mm)", "New trials", "Stop reason",
          "Initial trial", "Final polling trial", "Final polling steps (mm)"]);
        const coordinates = point => Object.entries(point || {}).map(([key, value]) => `${key}: ${metric(value)}`).join("; ") || "Unknown";
        for (const [index, point] of points.entries()) {
          const attempted = grid.search_starts?.find(start => start.start_index === index);
          const label = !index ? "Initial point" : index <= authored.length ?
            `Additional start ${index}` : `Automatic start ${index - authored.length}`;
          cells(starts, [label, coordinates(point),
            attempted ? metric(attempted.evaluations) : "Not reached", attempted?.stop_reason?.replaceAll("_", " ") ?? "Not reached",
            attempted?.initial_trial_key ?? "—", attempted?.final_trial_key ?? "—",
            attempted ? coordinates(attempted.final_steps_mm) : "—"]);
        }
        const restarts = document.createElement("p");
        restarts.textContent = "Additional starts run in the declared order after a minimum-step stop, within the same unique-trial and consumer budgets. " +
          (grid.request?.domain_restarts ? "Automatic starts follow your saved points; their exact returned coordinates are shown without browser recalculation. " : "") +
          "A cached start may add no new trials. Unreached starts remain unknown; these local searches do not establish a global optimum.";
        parent.append(restarts);
      }
      const trials = table(parent, "Adaptive alteration trials", ["Pattern design", "Variables (mm)",
        "Maximum violation (mm)", "Total violation (mm)", "Flat admission",
        ...(guidance ? ["Consumer admission", pareto ? "Declared objectives" : "Declared objective",
          ...(pareto ? ["Evaluated frontier"] : [])] : []), "Downstream selection", "Reason"]);
      for (const [i, row] of (grid.rows || []).entries()) {
        const design = row.design || {}, fit = available(design.fit);
        const passed = design.validation?.passed === true && fit?.passed === true;
        const candidate = row.consumer_comparison;
        const reading = worstCase && bounded ? row.consumer_worst_case?.reading :
          objectiveReading(candidate, guidance?.objective);
        const caseDecisions = row.consumer_cases || [];
        const materialDecisions = row.consumer_materials || [];
        const attempted = severalMaterials ? materialDecisions.length > 0 : matrixPareto ? caseDecisions.length > 0 : !!candidate;
        const admitted = !row.refusal && (severalMaterials ? materialDecisions.some(item => item.eligible === true) : matrixPareto ?
          policies.length > 0 && policies.every(policy => caseDecisions.some(item =>
            item.key === policy.key && item.comparison?.eligible === true)) :
          candidate?.eligible === true && caseDecisions.every(item => item.comparison?.eligible === true));
        const reasons = [row.refusal?.message, row.consumer_refusal?.message,
          ...(candidate?.exclusions || []).map(e => e.message),
          ...(matrixPareto ? caseDecisions.flatMap(item => [
            ...(item.comparison?.exclusions || []).map(e => `${item.key}: ${e.message}`),
            item.refusal?.message ? `${item.key}: ${item.refusal.message}` : null]) : []),
          ...materialDecisions.flatMap(item => [item.admission_refusal?.message, item.refusal?.message]
            .filter(Boolean).map(message => `${item.material_key}: ${message}`))]
          .filter((message, index, all) => message && all.indexOf(message) === index).join("; ");
        cells(trials, [design.key ?? "Unknown",
          design.variables_mm ? Object.entries(design.variables_mm).map(([key, value]) => `${key}: ${metric(value)}`).join("; ") : "Unknown",
          metric(row.max_fit_band_violation_mm), metric(row.total_fit_band_violation_mm),
          passed ? "Passed declared flat gates" : "Refused",
          ...(guidance ? [attempted ? (admitted ? "Eligible" : "Excluded") : "Not attempted",
            severalMaterials ? materialDecisions.map(item => `${item.material_key}: ${item.eligible ? "Eligible" : "Excluded"}; inspect material readings below`).join(" | ") || "Not attempted" :
            matrixPareto ? policies.map(({ key, policy }) => {
              const decision = caseDecisions.find(item => item.key === key);
              return `${key} [${basisText(policy.basis)}]: ` + policy.objectives.map(item =>
                `${objectiveLabel(item)} (${item.direction}): ${readingText(objectiveReading(decision?.comparison, item), item.region == null && policy.basis === "reported_bounds")}`).join("; ");
            }).join(" | ") || "Unknown" :
              pareto ? objectives.map(item => `${objectiveLabel(item)}: ${readingText(objectiveReading(candidate, item), item.region == null && bounded)}`).join("; ") || "Unknown" :
                readingText(reading) + (worstCase && reading ?
                limitingCases(row.consumer_case_key, row.consumer_worst_case?.reported_bound_case_keys) : ""),
            ...(pareto ? [admitted ? ((pareto.evaluated_trial_keys || []).includes(design.key) ?
              "Nondominated among evaluated trials" : "Dominated among evaluated trials") : "Not admitted"] : [])] : []),
          row.selected === true ? "Selected" : "Not selected",
          reasons || (passed ? "Passed declared targets" : "Inspect retained validation")]);
        if (materialDecisions.length) {
          const materials = table(parent, `${design.key ?? "Unknown design"}: guidance material admission`,
            ["Material", "Material admission", "Case", "Readings", "Exclusions or consumer refusal"]);
          for (const item of materialDecisions) {
            const decisions = item.cases?.length ? item.cases : [{ comparison: item.comparison, refusal: item.refusal }];
            for (const decision of decisions) cells(materials, [item.material_key,
              item.eligible === true ? "Eligible guidance material" : "Excluded guidance material", decision.key ?? "Single study",
              formatComparisonReadings(decision.comparison, decision.key),
              [item.admission_refusal?.message, item.refusal?.message, decision.refusal?.message,
                ...(decision.comparison?.exclusions || []).map(reason => reason.message)]
                .filter((message, index, all) => message && all.indexOf(message) === index).join("; ") || "None"]);
          }
        }
        if (row.consumer_cases?.length) {
          const cases = table(parent, `${design.key ?? "Unknown design"}: operating-case admission`,
            ["Case", "Admission", "Readings", "Exclusions or consumer refusal"]);
          for (const item of row.consumer_cases) cells(cases, [item.key,
            item.comparison?.eligible === true ? "Eligible under declared policy" : "Excluded",
            formatComparisonReadings(item.comparison, item.key),
            [...(item.comparison?.exclusions || []).map(reason => reason.message), item.refusal?.message]
              .filter(Boolean).join("; ") || "None"]);
        }
        if (row.seam_violations?.length) {
          const seams = table(parent, `${design.key ?? "Unknown design"}: seam restoration measurements`,
            ["Seam", "Edge A", "Edge B", "Section", "Residual (mm)", "Tolerance (mm)", "Canonical check"]);
          for (const item of row.seam_violations) {
            const measurements = [{ label: "Whole seam", measurement: item.length },
              ...(item.notch_intervals || []).map((measurement, index) => ({ label: `Notch interval ${index + 1}`, measurement }))];
            for (const { label, measurement } of measurements) cells(seams, [item.seam ?? "Unnamed seam", item.a, item.b, label,
              metric(measurement?.residual_mm), metric(measurement?.tolerance_mm),
              measurement?.within_tolerance === true ? "Within tolerance" :
                measurement?.within_tolerance === false ? "Outside tolerance" : "Unknown"]);
          }
        }
        if (row.constraint_violations?.length) {
          const limits = table(parent, `${design.key ?? "Unknown design"}: comparison-limit violations`,
            ["Material", "Case", "Metric", "Guard basis", "Unit", "Minimum shortfall", "Maximum excess"]);
          for (const item of row.constraint_violations) cells(limits, [item.material_key, item.case_key ?? "Single study",
            item.metric + (item.region != null ? ` — region ${item.region}` : ""), basisText(item.basis), item.unit,
            item.minimum_shortfall == null ? "Not declared" : metric(item.minimum_shortfall),
            item.maximum_excess == null ? "Not declared" : metric(item.maximum_excess)]);
        }
        if (typeof design.altered_pattern_json === "string") {
          const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
          link(op, actions, {name: `adaptive-design-${i + 1}-pattern.json`, text: design.altered_pattern_json, mime: "application/json"});
        }
        designTreatments(op, parent, design, `adaptive-design-${i + 1}`, design.key ?? "Unknown design");
        detail(parent, `${design.key ?? "Unknown design"}: adaptive trial, unrounded fit and body identity (display only)`, row);
      }
    } else if (grid.fit_screening) {
      const screening = grid.fit_screening;
      const search = table(parent, "Fit screening before manufacturing and simulation",
        ["Declared grid points", "Flat screened", "Passed flat gates", "Rejected", "Selected for consumers",
          "Passing designs not selected", "Unvisited grid points"]);
      cells(search, [metric(grid.total_grid_points), metric(screening.screened_designs), metric(screening.qualified_designs),
        metric(screening.rejected_designs), metric(screening.selected_designs), metric(screening.qualified_designs_omitted),
        metric(screening.unvisited_designs)]);
      const scope = document.createElement("p");
      scope.textContent = (screening.complete_fit_screening === true ?
        "Every declared grid point received flat geometry and fit screening. " :
        "The flat-screening allowance left unvisited grid points; their feasibility remains unknown. ") +
        (screening.all_qualified_designs_selected === true ?
          "Every passing screened design was selected for the requested consumers. " :
          "Some passing screened designs were not selected for manufacturing or simulation; their downstream results remain unknown. ") +
        "The original baseline remains visible. Flat fit targets do not establish physical garment fit or a continuous or global optimum.";
      parent.append(scope);
      const screened = table(parent, "Screened garment designs",
        ["Pattern design", "Variables (mm)", "Flat admission", "Downstream selection", "Reason"]);
      for (const [i, row] of (screening.rows || []).entries()) {
        const design = row.design || {}, fit = available(design.fit);
        const passed = design.validation?.passed === true && fit?.passed === true;
        cells(screened, [design.key ?? "Unknown",
          design.variables_mm ? Object.entries(design.variables_mm).map(([key, value]) => `${key}: ${metric(value)}`).join("; ") : "Unknown",
          passed ? "Passed declared flat gates" : "Refused",
          row.selected === true ? "Selected" : "Not selected",
          row.refusal?.message || (passed ? "Passed declared targets" : "Inspect retained validation")]);
        if (typeof design.altered_pattern_json === "string") {
          const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
          link(op, actions, {name: `screened-design-${i + 1}-pattern.json`, text: design.altered_pattern_json, mime: "application/json"});
        }
        designTreatments(op, parent, design, `screened-design-${i + 1}`, design.key ?? "Unknown design");
        detail(parent, `${design.key ?? "Unknown design"}: screened operations, body identity and fit evidence (display only)`, row);
      }
    } else {
      const search = table(parent, "Declared alteration search",
        ["Generated designs", "Declared grid points", "Omitted designs", "Enumeration"]);
      cells(search, [metric(grid.generated_designs), metric(grid.total_grid_points), metric(grid.omitted_designs),
        grid.complete_grid_enumeration === true ? "Complete declared grid" :
          grid.budget_exhausted === true ? "Stopped at design budget" : "Incomplete"]);
      const scope = document.createElement("p");
      scope.textContent = grid.complete_grid_enumeration === true ?
        "Every declared grid point was generated. Candidate validation and consumer results still govern eligibility; this is not a continuous or global optimum." :
        "The frontier is conditional on visited designs. Omitted grid points remain unknown and may contain better feasible designs.";
      parent.append(scope);
    }
    detail(parent, grid.schema === "ftx-design-adaptive-search/1" ?
      "Exact adaptive bounds, linked sites, steps and search allowance (display only)" :
      "Exact alteration grid, linked sites and search allowance (display only)", grid);
  }
  const t = table(parent, "Pattern designs and material choices",
    ["Alternative", "Pattern design", "Material choice", "Alteration operations", "Geometry"]);
  const fitTable = study.alternatives.some(row => row.design?.fit || row.design?.variables_mm) ?
    table(parent, "Design variables and declared fit targets",
      ["Alternative", "Variables (mm)", "Body measurement basis", "Fit admission"]) : null;
  for (const [i, row] of study.alternatives.entries()) {
    const design = row.design, fit = available(design?.fit);
    cells(t, [row.key, design?.key ?? "Unknown", design?.material_key ?? "Unknown",
      Array.isArray(design?.operations) ? String(design.operations.length) : "Unknown",
      design?.geometry_changed === true ? "Changed" : design?.geometry_changed === false ? "Unchanged" : "Unavailable"]);
    if (!design) continue;
    if (fitTable) cells(fitTable, [row.key,
      design.variables_mm ? Object.entries(design.variables_mm).map(([key, value]) => key + ": " + metric(value)).join("; ") :
        design.key === "baseline" ? "Original baseline" : "Not parameterized",
      fit?.body_identity?.provenance || (design.fit ? "Unavailable" : "Not requested"),
      !design.fit ? "Not requested" : !fit ? state(design.fit) :
        fit.passed === true ? "Passed declared targets" : "Targets not met"]);
    if (fit) {
      const points = table(parent, row.key + ": canonical flat fit measurements",
        ["Point", "Body (mm)", "Finished (mm)", "Ease (mm)", "Target min / nominal / max (mm)", "Status", "Residual (mm)"]);
      for (const point of Array.isArray(fit.validation?.points) ? fit.validation.points : []) {
        cells(points, [point.label ?? point.id ?? "Unknown", metric(point.body_mm), metric(point.finished_mm),
          metric(point.ease_mm), Array.isArray(point.target_mm) ? point.target_mm.map(value => metric(value)).join(" / ") : "Unknown",
          point.status ?? "Unknown", metric(point.residual_mm)]);
      }
      detail(parent, row.key + ": selected body identity and complete flat fit validation (display only)", fit);
    }
    if (typeof design.altered_pattern_json === "string") {
      const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
      link(op, actions, { name: `alternative-${i + 1}-design-pattern.json`,
        text: design.altered_pattern_json, mime: "application/json" });
    }
    designTreatments(op, parent, design, `alternative-${i + 1}`, row.key);
    detail(parent, `${row.key}: exact alteration inputs, geometry identities and validation (display only)`, {
      key: design.key, material_key: design.material_key, operations: design.operations, variables_mm: design.variables_mm,
      source_pattern_sha256: design.source_pattern_sha256, altered_pattern_sha256: design.altered_pattern_sha256,
      geometry_changed: design.geometry_changed, validation: design.validation, fit: design.fit, treatments: design.treatments,
      refusal: row.binding?.refusal });
  }
}
function useStudyPattern(op, study, row) {
  if (!ready || pending || sections.get(op).study !== study) return;
  const raw = available(row.binding)?.pattern_json;
  if (typeof raw !== "string") return;
  try {
    installDerivedPattern(raw, `Study candidate ${row.key}`);
    $("status").textContent = "Candidate pattern loaded with its exact material selections. Review the current body, fit and process inputs, then Freeze selections and bind to recompute consumers. Study alterations now start from this candidate.";
    controls();
  } catch (e) { error(String(e.message || e)); controls(); }
}
function manufacturingComparison(op, parent, study, computed, casePolicies = {}) {
  sections.get(op).study = study;
  designComparison(op, parent, study, casePolicies);
  if (study.alternatives.some(row => typeof available(row.binding)?.pattern_json === "string")) {
    const note = document.createElement("p");
    note.textContent = "Use a candidate pattern to continue with its exact evaluated geometry and material assignments. " +
      "Review its refusals and current body, fit and process inputs before binding and recomputing consumers. Selection does not carry forward a fit verdict or choose a comparison winner.";
    parent.append(note);
  }
  if (study.alternatives.some(row => row.choices)) {
    const choices = table(parent, "Material combinations evaluated by the study", ["Alternative", "Group choices"]);
    for (const row of study.alternatives) cells(choices, [row.key,
      Object.entries(row.choices || {}).map(([group, choice]) => `${group}: ${choice}`).join("; ")]);
  }
  const t = table(parent, "Independent manufacturing outcomes", ["Alternative", "Binding", "Cutting", "Sewing", "Purchasing",
    "Stock area (m²)", "Cut area (m²)", "Complete stock mass (kg)", "Proven least order cost", "Stitch intervals", "Feed-only seconds"]);
  for (const [i, row] of study.alternatives.entries()) {
    const m = row.metrics || {}, purchase = available(row.purchasing);
    const cost = metric(m.least_observed_independent_order_total);
    cells(t, [row.key, state(row.binding), state(row.cutting), state(row.sewing),
      purchase?.complete_offer_coverage === false ? "Incomplete offer coverage" : state(row.purchasing),
      metric(m.stock_area_m2), metric(m.external_cut_area_m2), metric(m.stock_mass_kg),
      cost === "Unknown" ? cost : `${cost} ${purchase?.currency || "(currency unavailable)"}`,
      metric(m.stitch_intervals), metric(m.feed_seconds)]);
    const binding = available(row.binding);
    const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
    if (typeof binding?.pattern_json === "string") {
      link(op, actions, { name: `alternative-${i + 1}-pattern.json`, text: binding.pattern_json, mime: "application/json" });
      const button = document.createElement("button"); button.type = "button";
      button.textContent = `Use ${row.key} pattern`;
      button.onclick = () => useStudyPattern(op, study, row);
      sections.get(op).adoptions.push(button); actions.append(button);
    }
    detail(parent, `${row.key}: frozen assignments and source observations (display only)`, {
      pattern_sha256: binding?.pattern_sha256, choices: row.choices, frozen_changes: row.frozen_changes, pieces: binding?.pieces,
      refusals: { binding: row.binding.refusal, cutting: row.cutting.refusal, finite_stock: row.finite_stock?.refusal,
        cutting_job: row.cutting_job?.refusal, sewing: row.sewing.refusal, purchasing: row.purchasing.refusal } });
    if (purchase?.schema === "ftx-cut-procurement/3") {
      splitProcurementResult(parent, purchase, `${row.key}: whole-marker supplier allocation`);
    }
    sewingWorkholding(parent, available(row.sewing), row.key);
    sewingHandling(parent, available(row.sewing), row.key);
    sewingParallel(parent, available(row.sewing), row.key);
    sewingRouting(parent, available(row.sewing), row.key);
    sewingAccess(parent, available(row.sewing), row.key);
    knifeProgramResult(parent, available(row.cutting)?.program, row.key, available(row.cutting)?.program_refusal);
  }
  if (study.alternatives.some(row => row.finite_stock && row.finite_stock.status !== "not_requested")) {
    const stock = table(parent, "Finite hides and remnants — used physical inventory", ["Alternative", "Finite stock",
      "Used items", "Used gross area (m²)", "Allocated cut area (m²)", "Complete used-stock mass (kg)"]);
    for (const row of study.alternatives) {
      const m = row.metrics || {};
      cells(stock, [row.key, state(row.finite_stock), metric(m.used_stock_count), metric(m.used_stock_gross_area_m2),
        metric(m.finite_stock_external_cut_area_m2), metric(m.used_stock_mass_kg)]);
      const plan = available(row.finite_stock);
      knifeProgramResult(parent, plan?.program, `${row.key}: finite stock`, plan?.program_refusal);
      if (plan) detail(parent, `${row.key}: physical stock, defects and allocated pieces (display only)`, plan);
    }
  }
  sewingSelection(parent, study.alternatives);
  manufacturingSewingMetrics(op, parent, study, computed);
}
function sewingSelection(parent, alternatives) {
  if (alternatives.some(row => row.sewing_selection && row.sewing_selection.status !== "not_requested")) {
    const routeSearch = alternatives.some(row => {
      const result = available(row.sewing_selection);
      return result?.request?.schema === "ftx-sewing-selection/6" || result?.selected_route != null;
    });
    const selection = table(parent, routeSearch ? "Material-specific sewing recipe and route search" : "Material-specific sewing recipe search",
      ["Alternative", "Status", ...(routeSearch ? ["Chosen route"] : []), "Chosen recipes",
      "Trials evaluated", "Search complete", "Budget exhausted", "Listed optimum proved", "Unresolved trials"]);
    for (const row of alternatives) {
      const plan = available(row.sewing_selection);
      const choices = plan?.selected_choices ? Object.entries(plan.selected_choices)
        .map(([operation, recipe]) => `${operation}: ${recipe}`).join("; ") :
        plan ? "No listed recipe selected" : "Unavailable";
      cells(selection, [row.key, state(row.sewing_selection),
        ...(routeSearch ? [plan?.selected_route ?? (plan ? "No route selected" : "Unavailable")] : []),
        choices || "Original recipes", metric(plan?.trials?.length),
        plan ? String(plan.search_complete) : "Unknown", plan ? String(plan.budget_exhausted) : "Unknown",
        plan ? String(plan.optimality_proven) : "Unknown", metric(plan?.unresolved_trials)]);
      detail(parent, `${row.key}: sewing recipe choices, work limits and refusals (display only)`,
        plan || { refusal: row.sewing_selection?.refusal });
    }
    const costSearches = alternatives.filter(row => {
      const result = available(row.sewing_selection);
      return result?.request?.objective === "minimize_thread_observed_order_cost" ||
        result?.objective_currency != null;
    });
    if (costSearches.length) {
      const costs = table(parent, "Thread-cost-directed recipe search", ["Alternative",
        "Selected complete thread order cost", "Currency", "Listed cost optimum proved", "Unresolved trials"]);
      for (const row of costSearches) {
        const result = available(row.sewing_selection);
        cells(costs, [row.key, metric(result.selected_thread_order_cost), result.objective_currency ?? "Unknown",
          String(result.optimality_proven), metric(result.unresolved_trials)]);
      }
      const routedCosts = costSearches.filter(row => {
        const result = available(row.sewing_selection);
        return result.request?.schema === "ftx-sewing-selection/6" || result.selected_route != null;
      });
      if (routedCosts.length) {
        const trials = table(parent, "Complete thread order costs by recipe and route",
          ["Alternative", "Route", "Recipes", "Complete order cost", "Currency", "Cost availability", "Deadline admission", "Reason"]);
        for (const row of routedCosts) {
          const result = available(row.sewing_selection);
          for (const trial of result.trials || []) {
            const deadline = trial.completion_deadline;
            const cost = trial.refusal ? "Plan refused" :
              trial.objective_unavailable || trial.thread_order_cost == null ? "Unresolved" : "Complete order";
            const admission = deadline ?
              ({ feasible: "Meets deadline", excluded: "Misses deadline (proved)", unresolved: "Unresolved" }[deadline.status] || "Unknown") :
              result.request?.completion_deadline_milliseconds != null ? "Unknown" : "Not requested";
            const reasons = [trial.refusal?.message, trial.objective_unavailable?.message, deadline?.reason]
              .filter((message, index, all) => message && all.indexOf(message) === index).join("; ");
            cells(trials, [row.key, trial.route_choice ?? "Unknown",
              Object.entries(trial.choices || {}).map(([operation, recipe]) => `${operation}: ${recipe}`).join("; ") || "Original recipes",
              metric(trial.thread_order_cost), result.objective_currency ?? "Unknown", cost, admission,
              reasons || "Inspect retained source-qualified order"]);
          }
        }
        const scope = document.createElement("p");
        scope.textContent = "Route costs use each authored fixed assignment's actual qualified recipe and complete thread order. " +
          "Eligible-cell assignment searches are not admitted for this cost objective. " +
          "A complete fixed-route order does not require proof of the shortest makespan. " +
          "Any declared deadline is checked independently; a cheap excluded or unresolved trial does not become the selected route.";
        parent.append(scope);
      }
      const scope = document.createElement("p");
      scope.textContent = "Recipe selection uses each complete job's source-qualified thread orders, including supplier minimums, " +
        "increments and applicable price tiers. Trials with incomplete consumption or prices remain unresolved. " +
        "A retained order can be usable before the search is complete; the proof applies only to the declared recipes and dated observations. " +
        "Cutting costs, setup time and undeclared supplier bundles are outside this objective.";
      parent.append(scope);
    }
    const feedSearches = alternatives.filter(row => ["minimize_routed_feed_milliseconds", "minimize_parallel_feed_milliseconds"]
      .includes(available(row.sewing_selection)?.request?.objective));
    if (feedSearches.length) {
      const parallelFeed = feedSearches.some(row =>
        available(row.sewing_selection)?.request?.objective === "minimize_parallel_feed_milliseconds");
      const milliseconds = value => Number.isSafeInteger(value) && value >= 0 ? String(value) : "Unknown";
      const selected = table(parent, parallelFeed ? "Scheduled feed-work recipe search" : "Routed feed-work recipe search",
        ["Alternative", "Selected scheduled feed work (ms)", "Listed feed minimum proved", "Unresolved trials"]);
      const trials = table(parent, parallelFeed ? "Scheduled feed work by recipe and allocation" : "Scheduled feed work by recipe and route",
        ["Alternative", "Route and recipes", "Scheduled feed work (ms)", "Raw feed work (s)",
          "Feed minimum proved", "Availability", "Reason"]);
      for (const row of feedSearches) {
        const result = available(row.sewing_selection);
        cells(selected, [row.key, milliseconds(result.selected_scheduled_feed_milliseconds),
          String(result.optimality_proven), metric(result.unresolved_trials)]);
        for (const trial of result.trials || []) {
          const recipes = Object.entries(trial.choices || {})
            .map(([operation, recipe]) => operation + ": " + recipe).join("; ") || "Original recipes";
          cells(trials, [row.key, [trial.route_choice, recipes].filter(Boolean).join("; "),
            milliseconds(trial.scheduled_feed_milliseconds), metric(trial.feed_seconds),
            trial.feed_optimality_proven == null ? "Unknown" : String(trial.feed_optimality_proven),
            trial.refusal ? "Plan refused" : trial.objective_unavailable || trial.scheduled_feed_milliseconds == null ?
              "Unresolved" : trial.completion_deadline?.status === "excluded" ? "Misses deadline (proved)" :
              trial.completion_deadline?.status === "unresolved" ? "Deadline unresolved" : "Complete candidate",
            trial.refusal?.message || trial.objective_unavailable?.message ||
              trial.completion_deadline?.reason || (result.request?.objective === "minimize_parallel_feed_milliseconds" ?
                "Inspect retained cell allocation timing" : "Inspect retained route timing")]);
        }
      }
      const scope = document.createElement("p");
      scope.textContent = (parallelFeed ?
        "Parallel allocations minimize feed rounded upward once per used cell; routed allocations sum separately rounded operation feeds. " :
        "This objective minimizes the summed integer millisecond feed durations of actual assigned operations. ") +
        "Raw feed seconds and elapsed completion are separate quantities. A retained candidate can be usable before its feed minimum " +
        "is proved; unresolved trials prevent proof across all declared recipes and allocations.";
      parent.append(scope);
    }
    const tardinessSearches = alternatives.filter(row => {
      const result = available(row.sewing_selection);
      return result?.request?.objective === "minimize_maximum_tardiness_milliseconds" ||
        result?.schema === "ftx-sewing-selection-report/10" ||
        result?.selected_maximum_tardiness_milliseconds != null;
    });
    if (tardinessSearches.length) {
      const milliseconds = value => Number.isSafeInteger(value) && value >= 0 ? String(value) : "Unknown";
      const selected = table(parent, "Maximum delivery tardiness recipe search",
        ["Alternative", "Selected maximum tardiness (ms)", "Listed delivery optimum proved", "Unresolved trials"]);
      const trials = table(parent, "Maximum delivery tardiness by recipe and route",
        ["Alternative", "Route and recipes", "Maximum tardiness (ms)", "Raw feed work (s)",
          "Delivery optimum proved", "Availability", "Reason"]);
      for (const row of tardinessSearches) {
        const result = available(row.sewing_selection);
        cells(selected, [row.key, milliseconds(result.selected_maximum_tardiness_milliseconds),
          String(result.optimality_proven), metric(result.unresolved_trials)]);
        for (const trial of result.trials || []) {
          const recipes = Object.entries(trial.choices || {})
            .map(([operation, recipe]) => operation + ": " + recipe).join("; ") || "Original recipes";
          cells(trials, [row.key, [trial.route_choice, recipes].filter(Boolean).join("; "),
            milliseconds(trial.maximum_tardiness_milliseconds), metric(trial.feed_seconds),
            trial.tardiness_optimality_proven == null ? "Unknown" : String(trial.tardiness_optimality_proven),
            trial.refusal ? "Plan refused" : trial.objective_unavailable || trial.maximum_tardiness_milliseconds == null ?
              "Unresolved" : trial.completion_deadline?.status === "excluded" ? "Misses deadline (proved)" :
              trial.completion_deadline?.status === "unresolved" ? "Deadline unresolved" : "Complete candidate",
            trial.refusal?.message || trial.objective_unavailable?.message ||
              trial.completion_deadline?.reason || "Inspect retained copy delivery timing"]);
        }
      }
      const scope = document.createElement("p");
      scope.textContent = "This objective minimizes the worst positive delay beyond authored garment due times at complete final unloading, " +
        "preserving the same source-qualified copy arrivals and windows across every candidate. Early deliveries score zero. " +
        "Batch makespan and raw feed seconds remain separate quantities. A retained candidate can be usable before the minimum tardiness " +
        "is proved; unresolved trials prevent proof across all declared recipes and routes.";
      parent.append(scope);
    }
    const deadlineSearches = alternatives.filter(row => {
      const result = available(row.sewing_selection);
      return result?.request?.completion_deadline_milliseconds != null ||
        result?.trials?.some(trial => trial.completion_deadline);
    });
    if (deadlineSearches.length) {
      const deadlines = table(parent, "Deadline-constrained sewing recipe search", ["Alternative", "Recipe and route",
        "Inclusive deadline (s)", "Complete schedule (s)", "Completion lower bound (s)", "Deadline admission",
        "Minimum completion proved", "Reason"]);
      const seconds = (milliseconds, fallback) => {
        if (!Number.isSafeInteger(milliseconds) || milliseconds < 0) return metric(fallback);
        // Preserve the exact integer clock even where adjacent milliseconds have identical f64 seconds.
        const digits = String(milliseconds).padStart(4, "0");
        const fraction = digits.slice(-3).replace(/0+$/, "");
        return digits.slice(0, -3) + (fraction ? `.${fraction}` : "");
      };
      for (const row of deadlineSearches) {
        const result = available(row.sewing_selection);
        for (const trial of result.trials || []) {
          const deadline = trial.completion_deadline;
          const recipe = Object.entries(trial.choices || {}).map(([operation, choice]) => `${operation}: ${choice}`).join("; ");
          const admission = trial.refusal ? "Plan refused" :
            ({ feasible: "Meets deadline", excluded: "Misses deadline (proved)", unresolved: "Unresolved" }[deadline?.status] || "Unknown");
          const reasons = [deadline?.reason, trial.refusal?.message, trial.objective_unavailable?.message]
            .filter((message, index, all) => message && all.indexOf(message) === index).join("; ");
          cells(deadlines, [row.key,
            [trial.route_choice, recipe || "Original recipes"].filter(Boolean).join("; "),
            seconds(deadline?.limit_milliseconds ?? result.request?.completion_deadline_milliseconds),
            seconds(deadline?.selected_makespan_milliseconds, deadline?.selected_completion_seconds),
            seconds(deadline?.lower_bound_makespan_milliseconds, deadline?.lower_bound_completion_seconds),
            admission, deadline?.timing_optimality_proven == null ? "Unknown" : String(deadline.timing_optimality_proven),
            reasons || "Inspect retained completion timing"]);
        }
      }
      const scope = document.createElement("p");
      scope.textContent = "Only complete schedules meeting the inclusive deadline compete for recipe selection. " +
        "A feasible schedule can qualify before its minimum time is proved. A late incumbent remains unresolved unless a valid lower bound " +
        "or proved minimum rules out the deadline. Feed and setup alone do not establish complete production time.";
      parent.append(scope);
    }
  }
}
function manufacturingSewingMetrics(op, parent, study, computed) {
  if (study.alternatives.some(row => row.metrics?.sewing_scheduled_feed_milliseconds != null) ||
      [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
        .some(item => item.metric === "sewing_scheduled_feed_milliseconds")) {
    const feed = table(parent, "Scheduled sewing feed work", ["Alternative", "Sewing", "Feed work (ms / batch)"]);
    for (const row of study.alternatives) {
      cells(feed, [row.key, state(row.sewing), metric(row.metrics?.sewing_scheduled_feed_milliseconds)]);
    }
    const note = document.createElement("p");
    note.textContent = "The selected qualified multi-cell schedule supplies each operation's separately rounded feed milliseconds. " +
      "Their complete batch sum excludes setup, handling, transfers and idle time. It is distinct from elapsed makespan and raw feed seconds. " +
      "Serial-only or unavailable schedules remain unknown; feasible search results do not prove minimum feed work.";
    parent.append(note);
  }
  if (study.alternatives.some(row => row.metrics?.sewing_maximum_tardiness_milliseconds != null) ||
      [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
        .some(item => item.metric === "sewing_maximum_tardiness_milliseconds")) {
    const milliseconds = value => Number.isSafeInteger(value) && value >= 0 ? String(value) : "Unknown";
    const tardiness = table(parent, "Maximum sewing delivery tardiness", ["Alternative", "Sewing", "Maximum tardiness (ms)"]);
    for (const row of study.alternatives) {
      cells(tardiness, [row.key, state(row.sewing), milliseconds(row.metrics?.sewing_maximum_tardiness_milliseconds)]);
    }
    const note = document.createElement("p");
    note.textContent = "Maximum delivery tardiness is the worst positive delay beyond authored garment due times at complete final unloading " +
      "for a tardiness-directed specialist-cell route. Early deliveries score zero. Batch makespan and raw feed seconds remain separate quantities. " +
      "Non-tardiness, parallel and serial schedules remain unknown; feasible search results do not prove minimum tardiness.";
    parent.append(note);
  }
  if (study.alternatives.some(row => row.metrics?.sewing_setup_seconds != null ||
      row.metrics?.sewing_feed_and_setup_seconds != null) ||
      [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
        .some(item => ["sewing_setup_seconds", "sewing_feed_and_setup_seconds"].includes(item.metric))) {
    const timing = table(parent, "Source-qualified sewing durations", ["Alternative", "Sewing",
      "Feed-only seconds", "Setup seconds", "Feed + setup seconds"]);
    for (const row of study.alternatives) {
      const m = row.metrics || {};
      cells(timing, [row.key, state(row.sewing), metric(m.feed_seconds),
        metric(m.sewing_setup_seconds), metric(m.sewing_feed_and_setup_seconds)]);
      const sewing = available(row.sewing);
      const source = sewing?.production?.parallel || sewing?.production?.routing ? null :
        (sewing?.production?.ordering || sewing?.ordering)?.timing;
      if (source) detail(parent, `${row.key}: setup timing evidence and selected schedule (display only)`, source);
    }
    const note = document.createElement("p");
    note.textContent = "Setup and feed + setup durations come from the selected qualified sewing plan and its declared timing evidence. " +
      "Missing timing stays unknown. These durations exclude undeclared handling, workholding and other machine-cycle work. " +
      "A feasible bounded-search result does not prove an optimal schedule.";
    parent.append(note);
  }
  sewingConsumablesComparison(parent, study.alternatives, computed);
  cuttingJobComparison(op, parent, study.alternatives);
  cutAndSewPurchasingComparison(parent, study.alternatives, computed);
  assemblyMassComparison(parent, study.alternatives);
  vaporComparison(op, parent, study.alternatives);
  if (study.screening) screening(parent, study.screening);
}
function sewingConsumablesComparison(parent, alternatives, computed) {
  const metrics = ["thread_required_length_m", "thread_required_mass_kg", "thread_observed_order_cost"];
  const requested = [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
    .some(item => metrics.includes(item.metric)) ||
    computed?.policy?.required_consumers?.some(name => ["sewing_consumables", "sewing_purchasing"].includes(name));
  if (!requested && !alternatives.some(row => available(row.sewing)?.consumables ||
      metrics.some(name => row.metrics?.[name] != null))) return;
  const totals = table(parent, "Thread for the selected sewing plan — complete or unknown",
    ["Alternative", "Production copies", "Thread quantities", "Required length (m)", "Thread purchasing", "Thread currency", "Complete order cost"]);
  for (const row of alternatives) {
    const plan = available(row.sewing), report = plan?.consumables, purchase = report?.purchasing;
    const complete = report?.complete_consumption_coverage === true;
    const quantity = report ? (complete ? "Complete channel coverage" : "Incomplete channel coverage") :
      plan ? "Not requested" : state(row.sewing);
    const pricing = purchase ? (purchase.complete_offer_coverage === true ? "Complete offer coverage" :
      "Incomplete offer coverage") : report || plan ? "Not requested" : state(row.sewing);
    const cost = metric(complete && purchase?.complete_offer_coverage === true ?
      (purchase.selected_observed_order_total ?? purchase.least_observed_independent_order_total) : null);
    const copies = report?.schema === "ftx-sewing-consumables/1" ? 1 : report?.production_copies;
    cells(totals, [row.key, metric(copies), quantity, metric(complete ? report.total_required_length_m : null), pricing,
      purchase?.currency || "Unknown", cost === "Unknown" ? cost : `${cost} ${purchase?.currency || "(currency unavailable)"}`]);
    if (report?.complete_mass_coverage != null || row.metrics?.thread_required_mass_kg != null ||
        [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
          .some(item => item.metric === "thread_required_mass_kg")) {
      const mass = table(parent, `${row.key}: consumed thread mass`,
        ["Mass coverage", "Complete consumed mass (kg)"]);
      cells(mass, [report?.complete_mass_coverage === true ? "Complete qualified yarn density" : "Incomplete or unavailable density",
        metric(complete && report?.complete_mass_coverage === true ? report.total_required_mass_kg : null)]);
      const yarns = table(parent, `${row.key}: exact yarn length and mass requirements`,
        ["Exact yarn snapshot", "Required length (m)", "Qualified linear density (kg/m)", "Consumed mass (kg)", "Missing mass evidence"]);
      for (const yarn of report?.material_requirements || []) cells(yarns, [yarn.material_sha256,
        metric(yarn.required_length_m), metric(yarn.mass?.linear_density_kg_m),
        metric(yarn.mass?.required_mass_kg), yarn.mass_unavailable_reason || (yarn.mass ? "None" : "Not supplied")]);
    }
    if (report?.operation_channels?.length) {
      const physicalCells = report.operation_channels.some(channel => typeof channel.cell === "string");
      const channels = table(parent, `${row.key}: selected operation and thread channel requirements`,
        [...(physicalCells ? ["Cell"] : []), "Operation", "Qualification", "Channel", "Exact yarn snapshot", "Traversed intervals", "Required length (m)"]);
      for (const channel of report.operation_channels) cells(channels, [...(physicalCells ? [channel.cell || "Unknown"] : []),
        channel.operation_id, channel.qualification_id,
        channel.channel_id, channel.material_sha256, metric(channel.stitch_intervals), metric(channel.required_length_m)]);
      if (report.operation_channels.some(channel => channel.per_copy)) {
        const perCopy = table(parent, `${row.key}: thread consumption per garment before production aggregation`,
          [...(physicalCells ? ["Cell"] : []), "Operation", "Channel", "Traversed intervals", "Traversal length (m)", "Start allowance (m)", "End allowance (m)", "Required length (m)"]);
        for (const channel of report.operation_channels) {
          const one = channel.per_copy;
          cells(perCopy, [...(physicalCells ? [channel.cell || "Unknown"] : []), channel.operation_id, channel.channel_id, metric(one?.stitch_intervals),
            metric(one?.traversal_length_m), metric(one?.start_allowance_m), metric(one?.end_allowance_m), metric(one?.required_length_m)]);
        }
      }
    }
    if (purchase?.order_allocation_optimality_proven != null) {
      const allocation = document.createElement("p");
      allocation.textContent = `${row.key}: ` + (purchase.order_allocation_optimality_proven ?
        "The least complete thread allocation among the listed offers is proved. " :
        purchase.complete_offer_coverage ? "A complete thread allocation is available; its minimum cost is unproved. " :
        "No complete thread allocation is available. ") +
        "Each operation/channel on each garment stays with one supplier; no mid-operation thread splice is inferred.";
      parent.append(allocation);
      const orders = table(parent, `${row.key}: complete thread orders across suppliers`,
        ["Exact yarn", "Offer", "Assigned operation / channel / garment", "Required length (m)",
          "Supplier order quantity", "Sale unit", "Merchandise cost", "Allocation search"]);
      for (const material of purchase.material_orders || []) {
        const result = material.allocation;
        for (const order of result?.selected_orders || []) {
          const assigned = (order.segment_indices || []).map(index => {
            const segment = purchase.segments?.[index], channel = report.operation_channels?.[segment?.operation_channel];
            return channel && segment ? `${channel.cell ? `${channel.cell} / ` : ""}${channel.operation_id} / ${channel.channel_id} / garment ${segment.copy + 1}` : "Unknown segment";
          }).join("; ");
          cells(orders, [material.requirement?.material_sha256 ?? "Unknown", order.offer?.quote?.offer_id ?? "Unknown",
            assigned, metric(order.required_length_m), metric(order.offer?.order_quantity), order.offer?.quote?.unit ?? "Unknown",
            `${metric(order.offer?.order_cost)} ${purchase.currency || "Unknown currency"}`,
            result.optimality_proven ? "Listed minimum proved" : result.budget_exhausted ? "Complete incumbent; budget ended" : "Unproved"]);
        }
      }
    }
    if (report?.missing_operations?.length || purchase?.unavailable_reason) {
      const missing = document.createElement("p");
      missing.textContent = `${row.key}: ` + (report.missing_operations || [])
        .map(item => `${item.cell ? `${item.cell} / ` : ""}${item.operation_id}: ${item.reason}`).join("; ") +
        (purchase?.unavailable_reason ? ` ${purchase.unavailable_reason}` : "");
      parent.append(missing);
    }
    detail(parent, `${row.key}: selected thread channels, exact yarns and order evidence (display only)`, {
      selected_recipe_choices: available(row.sewing_selection)?.selected_choices,
      selected_route: available(row.sewing_selection)?.selected_route,
      consumables: report || null, qualifications: plan?.options?.qualifications,
      cell_qualifications: (plan?.production?.routing?.cell_plans || plan?.production?.parallel?.cell_plans)?.map(source =>
        ({ cell: source.cell, qualifications: source.plan.options.qualifications })),
      request: plan?.options?.consumables, sewing_refusal: row.sewing?.refusal
    });
  }
  const note = document.createElement("p");
  note.textContent = "Thread demand follows every traversal in the selected sewing plan, with each declared start/end allowance applied once per operation and channel in each garment. " +
    "Partial channel rows are diagnostic; they are never a complete bill of materials or a priced subtotal. " +
    "Exact yarn requirements aggregate before supplier minimums, increments and observed stock are applied. " +
    "Study thread inventories use the same production copies as cutting; standalone sewing uses its explicitly declared production copies or one garment. " +
    "One continuous operation/channel requirement is retained without multiplying its splice-free length by the production count. " +
    "Qualified yarn linear density can supply consumed mass and convert kilogram offers while keeping supplier rounding in the original sale units. " +
    "Missing density leaves length-only results usable; mass never establishes an uninterrupted thread length. " +
    "Consumed thread includes the declared allowances and is not retained assembly mass. Explicit production schedules report their complete batch timing. " +
    "Thread prices retain their own currency and market; an explicitly requested cut-and-sew total separately checks complete fabric orders and a common source market. " +
    "Time-based recipe selection does not prove the least thread cost.";
  parent.append(note);
}
function cutAndSewPurchasingComparison(parent, alternatives, computed) {
  const requested = [...(computed?.policy?.objectives || []), ...(computed?.policy?.constraints || [])]
    .some(item => item.metric === "cut_and_sew_selected_order_cost") ||
    computed?.policy?.required_consumers?.includes("cut_and_sew_purchasing");
  if (!requested && !alternatives.some(row => row.cut_and_sew_purchasing &&
      row.cut_and_sew_purchasing.status !== "not_requested")) return;
  const t = table(parent, "Complete fabric + thread merchandise orders",
    ["Alternative", "Combined purchasing", "Garment copies", "Fabric cost", "Thread cost", "Complete selected cost",
      "Currency", "Order allocation proof", "Observed quantity coverage"]);
  for (const row of alternatives) {
    const r = available(row.cut_and_sew_purchasing);
    cells(t, [row.key, state(row.cut_and_sew_purchasing), metric(r?.production_copies),
      metric(r?.fabric_selected_order_cost), metric(r?.thread_selected_order_cost), metric(r?.selected_order_cost),
      r?.market?.currency || "Unknown", r ? (r.order_allocation_optimality_proven ? "Proved for fixed demands" :
        "Complete feasible orders; optimum unproved") : "Unknown",
      r ? (r.complete_observed_quantity_coverage ? "Complete observed capacity" : "Not fully observed") : "Unknown"]);
    detail(parent, `${row.key}: complete fabric and thread orders, common market and source history (display only)`,
      r || { refusal: row.cut_and_sew_purchasing?.refusal });
  }
  const note = document.createElement("p");
  note.textContent = "The total uses complete actual fabric orders and the selected sewing plan's complete thread orders for the same garment count. " +
    "Both sides share one comparable market and immutable quote history; current supplier stock aliases cannot supply both independently. " +
    "Supplier minimums, increments, tiers and declared capacity rules are already included by Rust. " +
    "A complete feasible total can remain available without a proved allocation minimum. Its proof applies to the fixed demands, not all designs, recipes or cell assignments. " +
    "Labor, equipment, unrepresented trims and costs outside the declared quote terms are outside this merchandise total. " +
    "A refused combined total leaves the independent fabric and thread results available for review.";
  parent.append(note);
}
function knifeProgramResult(parent, program, label = "Cutting plan", refusal) {
  if (!program) {
    if (refusal) {
      const note = document.createElement("p");
      note.textContent = `${label}: knife process unavailable — ${refusal.message}. Valid marker geometry and independent purchasing remain available.`;
      parent.append(note);
      detail(parent, `${label}: knife process refusal (display only)`, refusal);
    }
    return;
  }
  const profile = program.motion_profile;
  const exactStop = profile?.model === "trapezoidal_exact_stop/1";
  const drilling = program.drilling;
  if (profile) {
    const timing = table(parent, `${label}: retained knife timing model`,
      ["Timing model", "Cutting acceleration (mm/s²)", "Raised-travel acceleration (mm/s²)"]);
    cells(timing, [profile.model, metric(profile.cutting_acceleration_mm_s2), metric(profile.travel_acceleration_mm_s2)]);
  }
  const t = table(parent, `${label}: material-qualified knife paths`,
    ["Marker", "Process observation", "Cut paths", "Cut length (mm)", "Raised travel (mm)",
      "Cutting (s)", "Travel (s)", "Lift / lower (s)", drilling ? "Modeled process time (s)" : "Modeled path time (s)", "Travel ordering"]);
  for (const marker of program.markers || []) {
    const route = marker.selected;
    cells(t, [String(marker.marker + 1), marker.qualification, metric(route?.runs?.length),
      metric(route?.cut_length_mm), metric(route?.travel_length_mm), metric(route?.cutting_seconds),
      metric(route?.travel_seconds), metric(route?.lift_lower_seconds), metric(route?.modeled_path_seconds),
      marker.baseline_clearance_refusal ? "Feasible replacement traversal" :
        marker.improved ? (exactStop ? "Faster complete traversal" : "Shorter complete traversal") :
        program.travel_routing ? "Complete authored cut order" : "Complete authored traversal"]);
  }
  const recovered = (program.markers || []).filter(marker => marker.baseline_clearance_refusal);
  for (const marker of recovered) {
    const replacement = document.createElement("p");
    replacement.textContent = `${label}, marker ${marker.marker + 1}: the authored travel order could not clear the qualified fixtures. ` +
      "A complete checked replacement is retained with the same cutting paths and directions. Its time is not a saving against a feasible authored route.";
    parent.append(replacement);
    detail(parent, `${label}, marker ${marker.marker + 1}: authored travel refusal (display only)`, marker.baseline_clearance_refusal);
  }
  if (drilling) {
    const tool = table(parent, `${label}: retained drill configuration`,
      ["Drill model", "Tool", "Diameter (mm)", "Maximum sheet thickness (mm)", "Select drill (s)", "Select knife (s)"]);
    cells(tool, [drilling.model, drilling.tool, metric(drilling.diameter_mm), metric(drilling.maximum_thickness_mm),
      metric(drilling.select_drill_seconds), metric(drilling.select_knife_seconds)]);
    const phases = table(parent, `${label}: qualified drilling and tool selection`,
      ["Marker", "Drill observation", "Holes", "Drill cycles (s)", "Tool selection (s)"]);
    for (const marker of program.markers || []) {
      const route = marker.selected, count = route?.drills?.length || 0;
      cells(phases, [String(marker.marker + 1), count ? marker.drill_qualification : "Not used", metric(count),
        metric(route?.drilling_seconds ?? 0), metric(route?.tool_change_seconds ?? 0)]);
    }
    const drillingNote = document.createElement("p");
    drillingNote.textContent = "All admitted holes are drilled before knife cutting. Each hole retains its exact source center and diameter, " +
      "physical piece and copy, with a separate drill observation for the material and complete machine configuration. " +
      "Drill cycles include the qualified plunge, dwell and retract phases; selecting the drill and returning to the knife are counted separately. " +
      "Complete modeled process time includes these phases and raised travel between drills and knife paths. The cut-path count and cut length cover knife paths only. " +
      "The SVG distinguishes qualified drilled holes from the original drawing marks. Hole quality and machine execution require separate physical qualification.";
    parent.append(drillingNote);
  }
  if (program.travel_routing) {
    const routes = table(parent, `${label}: raised-tool fixture routing`,
      ["Marker", "Waypoint offset (mm)", drilling ? "Detoured moves before drills / cuts" : "Detoured moves before cuts", "Intermediate travel points", "Return points"]);
    for (const marker of program.markers || []) {
      const route = marker.selected;
      const waypoints = [...(route?.drills || []), ...(route?.runs || [])].map(run => run.travel_waypoints_mm?.length || 0);
      cells(routes, [String(marker.marker + 1), metric(program.travel_routing.waypoint_offset_mm),
        metric(waypoints.filter(count => count > 0).length), metric(waypoints.reduce((sum, count) => sum + count, 0)),
        metric(route?.return_waypoints_mm?.length || 0)]);
    }
    const routing = document.createElement("p");
    routing.textContent = "Raised-tool routes retain every intermediate point in the machine frame and use the qualified tool and fixture geometry. " +
      "The SVG preview shows the complete bed and selected travel routes. Reported travel distances and times include every detour and requested return. " +
      "The waypoint offset controls the bounded candidate search; it does not add measured clearance evidence or establish a globally shortest route. " +
      "Cutting paths, their directions and the internal-before-exterior phases remain unchanged.";
    parent.append(routing);
  }
  const loaded = (program.markers || []).filter(marker => marker.loading);
  if (loaded.length) {
    const placements = table(parent, `${label}: explicit stock loading`,
      ["Marker", "Stock lower-left on bed (mm)", "Marker-to-machine translation (mm)", "Whole stock bounds on bed (mm)"]);
    for (const marker of loaded) {
      cells(placements, [String(marker.marker + 1),
        marker.loading.lower_left_mm.map(metric).join(", "),
        marker.loading.marker_to_machine_offset_mm.map(metric).join(", "),
        marker.loading.stock_bounds_mm.map(metric).join(", ")]);
    }
  }
  const finite = (program.markers || []).filter(marker => marker.finite_stock);
  if (finite.length) {
    const frames = table(parent, `${label}: physical stock and machine placement`,
      ["Inventory marker", "Physical stock", "Frozen stock SHA-256", "Planning-frame translation to machine (mm)"]);
    for (const marker of finite) {
      const stock = marker.finite_stock;
      cells(frames, [String(marker.marker + 1), stock.stock_id, stock.stock_sha256,
        (stock.marker_to_machine_offset_mm || []).map(metric).join(", ")]);
    }
    const placement = document.createElement("p");
    placement.textContent = "Each used hide or remnant keeps its original inventory identity, outline, defects and occupied regions. " +
      "The whole stock bounding box is translated onto the declared bed without rotation; path coordinates use that machine frame. " +
      "The exact source-to-machine transform is retained below. Unused inventory is not a cutting program.";
    parent.append(placement);
  }
  const note = document.createElement("p");
  note.textContent = "Internal cuts finish before exterior pieces are released. Every path retains its authored geometry and direction; " +
    "the process observation is locked to the exact textile and full machine configuration. " +
    (exactStop ?
      "Times use the retained acceleration limits with a complete stop at every cutting and raised-travel vertex, including collinear vertices, detours and requested returns. " +
      "Each segment has a triangular or trapezoidal speed profile; the qualified feed and travel rates are speed limits. No vertices are merged and no corner blending is inferred. " +
      "Lift/lower phases remain separate. Loading, blade turning and inspection are outside this model. " :
      profile ? "Timing assumptions are retained in the exact source report below. " :
      "Times cover declared constant-rate cutting, raised travel and lift/lower phases. Loading, acceleration, blade turning and inspection are outside this model. ") +
    (program.budget_exhausted ? recovered.length ?
      "The ordering budget ended; complete checked traversals remain available. " :
      "The ordering budget ended; complete authored traversals remain available. " : "") +
    "This reviewable plan does not establish physical cut quality, an optimal route or permission to run a machine.";
  parent.append(note);
  detail(parent, `${label}: exact knife paths, material locks and process limits (display only)`, program);
}
function cuttingJobComparison(op, parent, alternatives, downloadReplay = true) {
  if (!alternatives.some(row => row.cutting_job && row.cutting_job.status !== "not_requested")) return;
  const note = document.createElement("p");
  note.textContent = "A complete cutting job allocates each physical instance and copy once, using its declared roll or finite-stock route. " +
    "Each alternative starts from the same original inventory. Purchasing is separate: an allocated job can retain incomplete or refused offers. " +
    "Download both frozen job files to replay with cut-job; the result does not authorize machine execution.";
  parent.append(note);
  const t = table(parent, "Complete cutting jobs — rolls, hides and remnants", ["Alternative", "Cutting job", "Complete inventory",
    "Allocated instances / copies", "Roll markers", "Used finite items", "Engaged stock area (m²)",
    "External cut area (m²)", "Complete engaged-stock mass (kg)", "Purchasing", "Proven least complete cost"]);
  for (const [i, row] of alternatives.entries()) {
    const r = available(row.cutting_job), purchase = r?.purchasing;
    const cost = metric(purchase?.least_observed_independent_order_total);
    cells(t, [row.key, state(row.cutting_job), r ? (r.complete_inventory ? "Yes" : "Incomplete") : "Unknown",
      metric(r?.inventory?.length), r ? (r.roll ? metric(r.roll.rolls?.length) : "0") : "Unknown",
      r ? (r.finite_stock ? metric(r.finite_stock.used_stock_count) : "0") : "Unknown",
      metric(r?.stock_area_m2), metric(r?.external_cut_area_m2), metric(r?.stock_mass_kg),
      purchase ? (purchase.complete_offer_coverage ? "Complete offer coverage" : "Incomplete offer coverage") : r ? "Not requested" : "Unknown",
      cost === "Unknown" ? cost : `${cost} ${purchase.currency}`]);
    detail(parent, `${row.key}: routed physical inventory, source materials and purchasing outcomes (display only)`,
      r || { refusal: row.cutting_job?.refusal });
    if (!r) continue;
    knifeProgramResult(parent, r.roll?.program, `${row.key}: roll route`, r.roll?.program_refusal);
    knifeProgramResult(parent, r.finite_stock?.program, `${row.key}: finite-stock route`, r.finite_stock?.program_refusal);
    if (r.resolved_routes?.length) {
      const routes = table(parent, `${row.key}: cutting routes for the selected materials`,
        ["Source piece", "Stock route", "Material snapshot"]);
      for (const route of r.resolved_routes) cells(routes, [route.piece,
        route.stock === "roll" ? "Roll" : route.stock === "finite_stock" ? "Finite hide, sheet or remnant" : "Unknown",
        route.material_sha256]);
    }
    const rollPurchase = available(purchase?.roll);
    if (rollPurchase?.schema === "ftx-cut-procurement/3") {
      const selected = table(parent, `${row.key}: complete mixed-stock purchasing`,
        ["Complete offer coverage", "Selected complete cost", "Proven least complete cost", "Allocation optimum proved"]);
      const showCost = value => value == null ? "Unknown" : `${metric(value)} ${purchase.currency}`;
      cells(selected, [purchase.complete_offer_coverage ? "Yes" : "No",
        showCost(purchase.selected_observed_order_total), showCost(purchase.least_observed_independent_order_total),
        String(purchase.order_allocation_optimality_proven)]);
      splitProcurementResult(parent, rollPurchase, `${row.key}: roll-route supplier allocation`);
    }
    if (!downloadReplay) continue;
    const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
    if (typeof r.pattern_json === "string") link(op, actions,
      { name: `alternative-${i + 1}-cut-job-pattern.json`, text: r.pattern_json, mime: "application/json" });
    if (typeof r.replay_request_json === "string") link(op, actions,
      { name: `alternative-${i + 1}-cut-job-request.json`, text: r.replay_request_json, mime: "application/json" });
  }
}
function vaporCoverageComparison(op, parent, alternatives, simulations, requested, filePrefix = "") {
  if (!requested && ![...simulations.values()].some(value => available(value)?.vapor_coverage)) return;
  const note = document.createElement("p");
  note.textContent = "Vapor paths use this alternative's draped geometry, declared physical layers and source-qualified vapor resistance. " +
    "Only covered regions contribute to the reported potential transfer. Uncovered body fractions and unassigned cloth remain explicit; " +
    "the covered subtotal is not whole-body transfer, actual sweat evaporation or cooling supplied to the dry heat simulation.";
  parent.append(note);
  const t = table(parent, "Draped layered vapor coverage — covered-region potentials", ["Alternative", "Vapor coverage", "Body area (m²)",
    "Covered area (m²)", "Uncovered area (m²)", "Unassigned cloth reference area (m²)",
    "Covered potential latent power (W)", "Covered potential water flow (kg/s)"]);
  for (const [i, row] of alternatives.entries()) {
    const evaluation = simulations.get(row.key), initial = available(evaluation), r = available(initial?.vapor_coverage), c = r?.coverage;
    cells(t, [row.key, initial ? state(initial.vapor_coverage) : state(evaluation), metric(c?.body_area_m2),
      metric(c?.covered_area_m2), metric(c?.uncovered_area_m2), metric(c?.unassigned_cloth_reference_area_m2),
      vaporMetric(c, "covered_potential_heat_flow_w"), vaporMetric(c, "covered_potential_mass_flow_kg_s")]);
    vaporBoundsNote(parent, c, `${row.key}: covered vapor source bounds`);
    detail(parent, `${row.key}: vapor coverage regions, source observations and boundary assumptions (display only)`,
      r || { refusal: initial?.vapor_coverage?.refusal || evaluation?.refusal });
    if (typeof r?.replay_request_json === "string") {
      const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
      link(op, actions, { name: `${filePrefix}alternative-${i + 1}-vapor-coverage-replay.json`, text: r.replay_request_json, mime: "application/json" });
    }
  }
}
function vaporComparison(op, parent, alternatives) {
  if (!alternatives.some(row => row.vapor && row.vapor.status !== "not_requested")) return;
  const note = document.createElement("p");
  note.textContent = "Each alternative resolves the declared vapor-stack layers from its final pattern assignments. " +
    "The common area and boundary pressures, films and latent heat are supplied assumptions. " +
    "These are potential transfer rates, not actual sweat evaporation, garment comfort or heat supplied to the separate thermal simulation. " +
    "Missing vapor observations do not erase independent manufacturing or simulation results.";
  parent.append(note);
  const t = table(parent, "Material-following potential vapor transfer", ["Alternative", "Vapor evaluation", "Declared area (m²)",
    "Total Ret (m²·Pa/W)", "Potential latent heat flow (W)", "Potential water mass flow (kg/s)", "Layer protocols"]);
  for (const [i, row] of alternatives.entries()) {
    const r = available(row.vapor);
    cells(t, [row.key, state(row.vapor), metric(r?.request.area_m2), vaporMetric(r, "total_resistance_m2_pa_w"),
      vaporMetric(r, "potential_heat_flow_w"), vaporMetric(r, "potential_mass_flow_kg_s"),
      r ? (r.mixed_protocols ? "Mixed; explicitly admitted" : "Reported protocols match") : "Unknown"]);
    vaporBoundsNote(parent, r, `${row.key}: vapor source bounds`);
    detail(parent, `${row.key}: vapor layers, source observations and boundary assumptions (display only)`,
      r || { refusal: row.vapor?.refusal });
    if (typeof r?.replay_request_json === "string") {
      const actions = document.createElement("div"); actions.className = "links"; parent.append(actions);
      link(op, actions, { name: `alternative-${i + 1}-vapor-replay.json`, text: r.replay_request_json, mime: "application/json" });
    }
  }
}
function resetOriginSource() {
  originSource = null; $("originEstimates").checked = false;
  $("originSourceSummary").textContent = "Inspect an exact source selection before preparing an approximation.";
  clear(["linearizeOrigin"]);
}
function originRequest() {
  if (!originSource) throw Error("Inspect an exact source selection before preparing an approximation.");
  if (!originSource.allowEstimates) throw Error("Author and inspect a new selection with allow_estimates:true before preparing an estimated law. Do not edit an existing digest in place.");
  if (!$("originEstimates").checked) throw Error("Explicitly admit the estimated local law over your authored strain domain.");
  const domain = originDomainFields.map(pair => pair.map(id => {
    const value = $(id).value.trim();
    if (!value || !Number.isFinite(Number(value))) throw Error("Supply all six finite Green strain limits; no domain is inferred.");
    return Number(value);
  }));
  const [reference, accessed_on, note] = originRationaleFields.map(id => $(id).value.trim());
  if (!reference || !accessed_on || !note) throw Error("Supply an approximation reference, access date and rationale for this domain.");
  // Only the operator's new fields are serialized here. Preserve the source's exact Rust JSON,
  // including its evidence policy and digest; all constitutive admission stays in the core.
  return `{"schema":"ftx-wang2011-linearization/1","material":${originSource.selectionJson},` +
    `"green_strain_domain":${JSON.stringify(domain)},"approximation_source":${JSON.stringify({ reference, accessed_on, note })}}`;
}
function useSteadySelection() {
  if (steadySource() !== "selection") {
    $("steadySource").value = "selection";
    $("steadyConsent").checked = false;
    invalidate(["thermalSteady"], true);
  }
}
// Wintherm imports retain per-run counts as JSON in a text condition. The
// optional annotation never sets a temperature limit or changes a selection.
function thermalReadingCounts(series) {
  const raw = series.conditions?.reading_counts_by_temperature;
  if (typeof raw !== "string") return null;
  let counts;
  try { counts = JSON.parse(raw); } catch { return null; }
  if (!counts || typeof counts !== "object" || Array.isArray(counts)) return null;
  const byTemp = new Map();
  for (const [key, n] of Object.entries(counts)) {
    // Python can retain "-0.0" for a reading just below zero.
    const temp = Number(key);
    if (!/^-?\d+(?:\.0)?$/.test(key) || !Number.isSafeInteger(temp) || byTemp.has(temp) ||
        !Number.isSafeInteger(n) || n < 1) return null;
    byTemp.set(temp, n);
  }
  if (byTemp.size !== series.points.length || series.points.some(p => !byTemp.has(p.temperature_c))) return null;
  return byTemp;
}
function thermalSources(parent, material, capabilities) {
  const response = material?.thermal_response;
  const properties = material?.properties, resistance = properties?.thermal_resistance;
  if (!properties || (!response && capabilities && !resistance && !properties.thermal_conductivity)) return;
  const panel = document.createElement("div");
  if (capabilities) panel.id = "thermalSources";
  panel.className = "comparison thermal-sources";
  parent.append(panel);
  const note = value => {
    const p = document.createElement("p"); p.textContent = value; panel.append(p);
  };
  if (response) note(`${response.specimen} · ${response.conditioning}`);
  else {
    note(material.name || material.id);
    const conditions = resistance?.conditions;
    if (conditions?.measurement_force_n) {
      note(`Applied force · ${conditions.measurement_force_n} N` +
        (conditions.loaded_contact_area ? `. Contact area · ${conditions.loaded_contact_area}` : ""));
    }
    if (capabilities?.steady_conduction?.ready) {
      note(resistance ? "Steady heat uses the sheet resistance directly." :
        "Steady heat uses the thickness and conductivity together.");
    }
  }
  if (properties.thickness?.conditions?.gauge_scope) note(properties.thickness.conditions.gauge_scope);
  const plate = properties.thickness?.conditions;
  if (plate?.geometry_sha256 && plate.ply_count && plate.pressure_pa && plate.lot && plate.replicate) {
    const plies = plate.ply_count === "1" ? "1 ply" : plate.ply_count + " plies";
    note(`Plate test · ${plies} · ${plate.pressure_pa} Pa · lot ${plate.lot} · replicate ${plate.replicate}`);
  }
  for (const [key, title] of [["thermal_resistance", "Sheet resistance"], ["thickness", "Thickness"],
    ["reported_thickness", "Reported gauge thickness"], ["areal_density", "Mass per area"],
    ["thermal_conductivity", "Conductivity"], ["specific_heat", "Specific heat"]]) {
    const q = properties[key];
    if (q) detail(panel, `${title} · ${Number(q.value.toPrecision(12))} ${q.unit} · ${q.evidence}`,
      { observation: q, source: material.sources[q.source] });
  }
  if (!response && !properties.specific_heat) note("Specific heat unavailable.");
  const seriesFields = response ? [["conductivity", "Conductivity"], ["specific_heat", "Specific heat"]] : [];
  const storage = capabilities?.transient_thermal;
  const interval = storage?.ready && Array.isArray(storage.value) ? storage.value : null;
  const revision = selectionRead;
  const canEvaluate = temp => interval && temp >= interval[0] && temp <= interval[1];
  if (seriesFields.some(([key]) => response[key]?.points?.some(p => canEvaluate(p.temperature_c)))) {
    note(`Choose a linked temperature to calculate resistance and heat capacity. Both are available from ${interval[0]} to ${interval[1]} °C. One property may require interpolation.`);
  }
  for (const [key, title] of seriesFields) {
    const series = response[key];
    if (!series) {
      if (!properties[key === "conductivity" ? "thermal_conductivity" : key]) note(title + " unavailable.");
      continue;
    }
    const heading = `${title} · ${series.unit} · ${series.evidence}`;
    if (series.polynomial) {
      note(heading + " · fitted law from " + series.polynomial.domain_c.join(" to ") + " °C.");
    } else {
      const counts = thermalReadingCounts(series);
      const t = table(panel, heading, ["°C", "Mean", "Reported SD", ...(counts ? ["Readings"] : [])]);
      for (const point of series.points) {
        const temp = point.temperature_c;
        const row = cells(t, [metric(temp), metric(point.mean),
          point.standard_deviation == null ? "Unreported" : metric(point.standard_deviation),
          ...(counts ? [counts.get(temp)] : [])]);
        if (canEvaluate(temp)) {
          const link = document.createElement("a");
          link.textContent = metric(temp);
          link.href = "#thermalPointTemperature";
          link.ariaLabel = `Evaluate at ${temp} °C`;
          link.onclick = event => {
            if (revision !== selectionRead || !inspected || pending || !ready) return event.preventDefault();
            $("thermalPointTemperature").value = String(temp);
            void execute("thermalPoint");
          };
          row.children[0].replaceChildren(link);
        }
      }
      if (counts) note("Readings include all observations at each temperature in one run. A single reading has no sample standard deviation.");
      else note("SD describes reported variation. A displayed zero can reflect rounding.");
    }
    note(series.method);
    if (series.conditions?.variability) note(series.conditions.variability);
    detail(panel, title + " source and test conditions", {
      source: material.sources[series.source], conditions: series.conditions
    });
  }
  if (capabilities?.steady_conduction?.ready) {
    const use = document.createElement("a");
    use.href = "#steadySource"; use.textContent = "Use this selection for steady heat flow";
    use.onclick = useSteadySelection;
    panel.append(use);
  }
}
function inspectResult(r, selectionJson) {
  invalidateThermalSelection();
  inspected = selectionJson || r.selection_json || text(r.selection);
  const revision = r.selection?.expected_sha256;
  $("steadyInspected").textContent = "Inspected material · " + (r.selection?.id || r.snapshot?.authored?.id || "see source above") +
    (revision ? " · " + revision.slice(0, 12) : "");
  if (preparedBy !== "linearizeOrigin") {
    resetOriginSource();
    const exact = selectionJson || r.selection_json;
    if (typeof exact === "string") {
      const selection = JSON.parse(exact); // Display and policy only; never reserialize the retained source.
      originSource = { selectionJson: exact, allowEstimates: selection.allow_estimates === true };
      $("originSourceSummary").textContent = `Retained source: ${selection.id}. SHA-256: ${selection.expected_sha256 || "not supplied"}. ` +
        (originSource.allowEstimates ? "Estimate policy admitted; choose and confirm the local domain below." :
          "Estimates are disabled. Author and inspect a new selection with allow_estimates:true to use this approximation.");
    }
  }
  $("detail").textContent = text(r.snapshot);
  $("capabilities").replaceChildren();
  const table = document.createElement("table");
  for (const [name, state] of Object.entries(r.capabilities)) {
    const row = document.createElement("tr"), a = document.createElement("th"), b = document.createElement("td");
    a.textContent = name.replaceAll("_", " ");
    const thermal = name === "steady_conduction" || name === "transient_thermal";
    const domain = thermal && Array.isArray(state.value) ? " · " + state.value.join(" to ") + " °C" : "";
    b.textContent = state.ready ? "Coefficient inputs available" + domain : state.refusal.message;
    row.append(a, b); table.append(row);
  }
  $("capabilities").append(table);
  thermalSources($("capabilities"), r.snapshot?.authored, r.capabilities);
}
function originResult(parent, r) {
  const domain = table(parent, "Authored approximation domain", ["Green strain component", "Lower", "Upper"]);
  for (const [i, label] of ["Warp E11", "Weft E22", "Engineering Green shear γ = 2E12"].entries()) {
    cells(domain, [label, ...r.input.green_strain_domain[i].map(metric)]);
  }
  const scope = document.createElement("p"); scope.textContent = r.model_scope; parent.append(scope);
  detail(parent, "Dated approximation rationale", r.input.approximation_source);
  detail(parent, "Source origin tangent in N/m (display only)", r.origin_tangent_n_m);
  return { schema: r.schema, source_material_id: r.input.material.id, source_sha256: r.source_sha256,
    input_sha256: r.input_sha256, prepared_material_sha256: r.selection.expected_sha256,
    next: "Review the prepared material's capabilities, then assign it or add it to a comparison. The original source remains retained for an explicit domain revision; this estimate does not establish garment fit or fill missing properties." };
}
function couponNumber(raw, label) {
  const n = Number(raw);
  if (raw.length > 64 || !/^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(raw) ||
      !Number.isFinite(n) || (n === 0 && /[1-9]/.test(raw.split(/e/i)[0]))) {
    throw Error("Supply a finite decimal for " + label + ".");
  }
  return n;
}
// Only native trace fields are eligible. Flux is never inferred from rounded power.
function historyMeter(quantity) {
  const match = /^(inside|outside)_(heat_w|flux_w_m2|mean_flux_w_m2)$/.exec(quantity);
  return match && { face: match[1], flux: match[2] !== "heat_w", mean: match[2] === "mean_flux_w_m2" };
}
function couponUnit(quantity) {
  if (quantity === "cell_centre_temperature") return "°C";
  return quantity === "inside_to_outside_flux" || historyMeter(quantity)?.flux ? "W/m²" : "W";
}
function couponPlan(op, saved = null) {
  const history = op === "thermalHistory", prefix = history ? "historyCheck" : "steadyCheck";
  if (!saved && !$(prefix + "Enabled").checked) return null;
  const value = key => saved ? String(saved[key] ?? "").trim() : $(prefix + key).value.trim();
  const whole = (raw, label) => {
    if (!/^\d+$/.test(raw) || !Number.isSafeInteger(Number(raw)) || Number(raw) < 1) {
      throw Error("Use a positive whole number for " + label + ".");
    }
    return Number(raw);
  };
  const specimen = value("Specimen"), method = value("Method");
  if (!specimen || !method || specimen.length > 512 || method.length > 2048) throw Error("Identify the specimen, repeat order and method for the independent check.");
  const repeats = whole(value("Count"), "planned repeats");
  if (repeats > 50) throw Error("Plan at most 50 repeats per observation.");
  const quantity = value("Quantity"), temperature = quantity === "cell_centre_temperature";
  if (history && !temperature && !historyMeter(quantity)) {
    throw Error("Choose cell temperature, power or heat flux for the heating history.");
  }
  if (!history && !["inside_to_outside_flux", "inside_to_outside_power"].includes(quantity)) {
    throw Error("Choose heat flux or total power for the steady comparison.");
  }
  const limit = couponNumber(value("Limit"), "maximum absolute error");
  const width = value("Width") ? couponNumber(value("Width"), "measurement uncertainty") : null;
  if (limit < 0 || (width !== null && width < 0)) throw Error("Error and uncertainty limits cannot be negative.");
  const plan = { specimen, method, repeats, maximum_absolute_error: limit, reading_half_width: width,
    quantity, unit: couponUnit(quantity) };
  if (history) {
    if (temperature) plan.cell = whole(value("Cell"), "sensor cell");
    plan.steps = value("Steps").split(/\s+/).map(raw => whole(raw, "each step"));
    if (plan.steps.length > 64 || plan.steps.some((v, i) => i && v <= plan.steps[i - 1])) {
      throw Error("Choose up to 64 strictly increasing steps, separated by spaces.");
    }
  }
  return plan;
}

async function thermalFile(id, request) {
  const raw = await read(id);
  const saved = JSON.parse(raw);
  if (request.op === "thermalHistory" && saved?.schema === "ftx-thermal-transient-report/1") {
    // Rerun the solver from its exact replay. Never use an imported trace as a prediction.
    const replay = saved.replay_request_json;
    let q;
    try { q = typeof replay === "string" && JSON.parse(replay); }
    catch { throw Error("Invalid heating replay. Choose the original report or thermal-history-replay.json."); }
    if (q?.schema !== "ftx-thermal-transient/1" || !Array.isArray(q.layers) || !q.layers.length ||
        !q.layers.every(l => l?.record && typeof l.expected_sha256 === "string" && /^[0-9a-f]{64}$/.test(l.expected_sha256))) {
      throw Error("Missing frozen material or source lock. Choose the original report or thermal-history-replay.json.");
    }
    return replay;
  }
  if (saved?.kind !== "thermal_prediction") return raw;
  if (request.coupon) throw Error("Uncheck the new comparison plan to use the plan in the saved prediction.");
  const p = saved.plan;
  if (!p || typeof saved.frozen_request_json !== "string" || !Array.isArray(saved.targets) ||
      saved.targets.length > 64 || (p.steps !== undefined && (!Array.isArray(p.steps) || p.steps.length > 64))) {
    throw Error("Choose the original thermal prediction download.");
  }
  request.coupon = couponPlan(request.op, { Specimen: p.specimen, Method: p.method, Count: p.repeats, Quantity: p.quantity,
    Limit: p.maximum_absolute_error, Width: p.reading_half_width, Cell: p.cell, Steps: p.steps?.join(" ") });
  if (JSON.stringify(request.coupon) !== JSON.stringify(p)) throw Error("The prediction plan does not match this calculation.");
  request.savedPrediction = saved;
  return saved.frozen_request_json;
}

function couponTargets(plan, r) {
  if (plan.quantity === "inside_to_outside_power") {
    // The steady engine owns both the unrounded power and the modeled area.
    return [{ location: "Steady power", area_m2: r.request.area_m2, prediction: r.power_w }];
  }
  if (!plan.steps) return [{ location: "Steady flux", prediction: r.state.flux_w_m2 }];
  const meter = historyMeter(plan.quantity);
  return plan.steps.map(step => {
    // The trace includes the initial state, every recorded step and always the final step.
    const at = step === r.steps ? r.trace.length - 1 : step / r.record_every;
    const sample = step <= r.steps && Number.isInteger(at) ? r.trace[at] : null;
    const time = step * r.step_seconds;
    const location = "Step " + step + " · " + (sample?.time_seconds ?? time) + " s · ";
    const missing = step > r.steps ? "Beyond duration" : !sample ? "Step not recorded" : null;
    if (meter) {
      const { face, flux, mean } = meter;
      const prediction = sample?.[plan.quantity] ?? null;
      const start = sample?.interval_start_seconds ?? null;
      const label = mean ? `mean flux from ${start ?? "?"} s` : flux ? "flux" : "power";
      return { location: location + face + " " + label, step, time_seconds: Number.isFinite(time) ? time : null,
        ...(mean ? { interval_start_seconds: start } : {}), face, area_m2: r.area_m2, prediction,
        reason: missing ?? (prediction === null ? (flux ? "Flux unavailable" : "Power unavailable") : null) };
    }
    const index = plan.cell - 1, layer = Math.floor(index / r.model.cells_per_layer);
    const prediction = sample?.temperature_c[index] ?? null;
    const reason = missing ?? (prediction === null ? "Cell unavailable" : null);
    return { location: location + "cell " + plan.cell,
      step, time_seconds: Number.isFinite(time) ? time : null, layer: r.model.layers[layer] ? layer + 1 : null,
      material_id: r.model.layers[layer]?.authored?.id ?? null, prediction, reason };
  });
}

// Only the final column is editable. Keep missing repeats and unrecorded steps
// in their original slots, including when two time points have the same reading.
function couponWorksheet(plan, targets) {
  const meter = historyMeter(plan.quantity);
  const header = meter ? ["face", "area_m2", "step", ...(meter.mean ? ["start_s", "end_s"] : ["time_s"]),
    "repeat", meter.flux ? "flux_W_m2" : "power_W"] :
    plan.steps ? ["cell", "step", "time_s", "repeat", "temperature_C"] :
    ["repeat", plan.quantity === "inside_to_outside_power" ? "power_W" : "flux_W_m2"];
  const rows = targets.flatMap(t => Array.from({ length: plan.repeats }, (_, i) =>
    plan.steps ? [...(meter ? [meter.face, t.area_m2] : [plan.cell]), t.step,
      ...(meter?.mean ? [t.interval_start_seconds ?? "?"] : []), t.time_seconds ?? "?", i + 1] : [i + 1]));
  const csv = [header.join(","), ...rows.map(r => r.join(",") + ",")].join("\r\n") + "\r\n";
  function parse(raw) {
    const lines = raw.replace(/^\uFEFF/, "").replace(/(?:\r\n?|\n)$/, "").split(/\r\n?|\n/);
    const separator = lines[0].includes("\t") ? "\t" : ",";
    if (lines[0] !== header.join(separator)) throw Error("Keep the worksheet header and units: " + header.join(", "));
    if (lines.length !== rows.length + 1) throw Error("Expected " + rows.length + " rows after the header. Keep every repeat and use ? for a missing reading.");
    const values = targets.map(() => []);
    rows.forEach((expected, i) => {
      const row = lines[i + 1].split(separator).map(s => s.trim());
      if (row.length !== header.length) throw Error("Row " + (i + 2) + " needs " + header.length + " columns.");
      expected.forEach((n, j) => {
        if (typeof n === "string" ? row[j] !== n : couponNumber(row[j], header[j] + " at row " + (i + 2)) !== n) {
          throw Error("Row " + (i + 2) + " needs " + header[j] + " = " + n + ". Keep the original worksheet order.");
        }
      });
      const reading = row.at(-1);
      if (!reading) throw Error("Enter a reading or ? at row " + (i + 2) + ".");
      values[Math.floor(i / plan.repeats)].push(reading);
    });
    const candidate = values.map(v => ({ value: v.join(" ") }));
    compareCoupon(plan, targets, candidate); // same numeric and physical limits as manual entry
    return candidate;
  }
  return { csv, parse };
}

function compareCoupon(plan, targets, readings) {
  const trials = [], coverage = { planned: plan.repeats * targets.length, compared: 0, within: 0,
    outside: 0, missing: 0, unavailable: 0, covered_by_reading_interval: plan.reading_half_width === null ? null : 0 };
  targets.forEach(({ location, prediction }, index) => {
    const values = readings[index].value.trim().split(/\s+/);
    if (values.length !== plan.repeats) throw Error(location + " needs " + plan.repeats + " entries. Use ? for a missing reading.");
    values.forEach((token, i) => {
      const observed = token === "?" ? null : couponNumber(token, location + ", repeat " + (i + 1));
      if (plan.quantity === "cell_centre_temperature" && observed !== null && observed < -273.15) throw Error("A temperature cannot be below absolute zero.");
      const error = observed === null || prediction === null ? null : prediction - observed;
      if (error !== null && !Number.isFinite(error)) throw Error("The difference exceeds the numeric range.");
      const status = observed === null ? "missing" : prediction === null ? "unavailable" :
        Math.abs(error) <= plan.maximum_absolute_error ? "within" : "outside";
      const covered = error === null || plan.reading_half_width === null ? null : Math.abs(error) <= plan.reading_half_width;
      coverage[status]++;
      if (error !== null) coverage.compared++;
      if (covered) coverage.covered_by_reading_interval++;
      trials.push({ target: index + 1, repeat: i + 1, observed, error, status, covered });
    });
  });
  return { trials, coverage, all_within_limit: coverage.within === coverage.planned };
}

function couponResult(op, section, request, msg) {
  const { coupon: plan, savedPrediction } = request;
  const stem = plan.steps ? "thermal-history" : "thermal-steady";
  const prefix = plan.steps ? "historyCheck" : "steadyCheck";
  const replay = msg.files.find(f => f.name === stem + "-replay.json")?.text;
  const box = document.createElement("div");
  box.className = "coupon-check"; section.comparison.append(box);
  if (!replay) { box.textContent = "No frozen input available for an independent comparison."; return; }
  const meter = historyMeter(plan.quantity), face = meter?.face;
  if (meter?.flux && msg.result.trace.some((s, i, trace) => i > 0 &&
      (!Number.isFinite(s[plan.quantity]) || (meter.mean && s.interval_start_seconds !== trace[i - 1].time_seconds)))) {
    box.textContent = "Flux check unavailable. Load an engine with complete boundary flux and interval data.";
    return;
  }
  const targets = couponTargets(plan, msg.result);
  if (savedPrediction && (savedPrediction.frozen_request_json !== replay ||
      JSON.stringify(savedPrediction.targets) !== JSON.stringify(targets))) {
    box.textContent = "The new calculation does not reproduce the saved prediction. Comparison withheld. Keep the original file and check the sources and engine.";
    return;
  }
  section.coupon = box;
  // Keep the Rust replay verbatim. The browser comparison is never a material observation or a solver input.
  const prediction = { kind: "thermal_prediction", plan, targets, frozen_request_json: replay, empirical_validation_claim: false,
    uncertainty_propagated: false, error_definition: "prediction minus reading" };
  const title = document.createElement("h4"), info = document.createElement("p");
  title.textContent = (savedPrediction ? "Replayed prediction · " : "Independent check · ") + plan.specimen;
  info.textContent = `Save the prediction before entering readings. Enter ${plan.repeats} values in order, separated by spaces. ` +
    `Use ? for a missing repeat. Maximum absolute error ${plan.maximum_absolute_error} ${plan.unit}. ` +
    (plan.reading_half_width === null ? "Reading uncertainty unknown." :
      `Reading intervals use ±${plan.reading_half_width} ${plan.unit} separately.`);
  const method = document.createElement("p"); method.textContent = plan.method;
  box.append(title, method, info);
  if (face || plan.quantity === "inside_to_outside_power") {
    const area = document.createElement("p");
    const direction = face === "inside" ? "Positive heat enters the inside face" :
      face === "outside" ? "Positive heat leaves the outside face" : "Total power";
    const reading = meter?.mean ? "mean flux for each listed interval" : meter?.flux ? "flux at each step end" : "watts";
    area.textContent = `${direction} over ${targets[0].area_m2} m². Check the meter covers this area and enter signed ${reading}.`;
    box.append(area);
  }
  link(op, box, { name: stem + "-prediction.json", text: text(prediction), mime: "application/json" });
  const feedback = document.createElement("p"), results = document.createElement("div");
  feedback.id = prefix + "Status"; feedback.role = "status";
  results.className = "thermal-samples";
  const key = op + "Readings";
  const reset = () => {
    if (section.coupon !== box) return;
    clear([key]); feedback.textContent = ""; results.replaceChildren();
  };
  const display = value => String(Number(value.toPrecision(7)));
  let numerical_sensitivity;
  if (plan.steps && msg.refinements) {
    const key = meter?.flux ? "flux_delta_w_m2" : face ? "power_delta_w" : "sensor_delta_c";
    const axes = msg.refinements.map(trial => ({ axis: trial.axis, step_seconds: trial.step,
      cells_per_layer: trial.cells, [key]: trial[key], refusal: trial.refusal }));
    numerical_sensitivity = { ...(face ? { face } : { cell: plan.cell }), definition: "refined minus original", axes };
    const panel = document.createElement("div");
    panel.className = "thermal-samples"; box.append(panel);
    const at = face ? face + " face" : "cell " + plan.cell;
    const t = table(panel, "Numerical sensitivity at " + at + " · refined minus original (" + plan.unit + ")",
      ["Step", "Half time step", "Three times the cells"]);
    for (const target of targets) {
      cells(t, [target.step, ...axes.map(trial => {
        const delta = trial[key]?.[target.step];
        return trial.refusal ? "Refused" : target.reason || (Number.isFinite(delta) ? display(delta) : "Unavailable");
      })]);
    }
    const note = document.createElement("p");
    note.textContent = "These changes do not adjust the prediction, error limit or reading interval. See the history report for any refinement refusals.";
    box.append(note);
  }
  const independent = document.createElement("input");
  const sheet = couponWorksheet(plan, targets);
  const panel = document.createElement("details"), summary = document.createElement("summary");
  summary.textContent = "Use a spreadsheet for " + (plan.repeats * targets.length) + " readings";
  panel.append(summary);
  link(op, panel, { name: stem + "-readings.csv", text: sheet.csv, mime: "text/csv;charset=utf-8" });
  const instructions = document.createElement("p");
  instructions.textContent = "Fill only the last column in " + plan.unit + ". Keep the header and every row in order. " +
    "Use a decimal point and ? for a missing reading. Confirm the specimen and repeat order before replacing the entries below.";
  const source = document.createElement("label"), file = document.createElement("input");
  source.textContent = "Open a filled CSV or TSV file ";
  file.type = "file"; file.id = prefix + "File"; file.accept = ".csv,.tsv"; source.append(file);
  const label = document.createElement("label"), paste = document.createElement("textarea");
  label.textContent = "Or paste the table including its header";
  paste.id = prefix + "Table"; paste.rows = 4; paste.autocomplete = "off"; label.append(paste);
  const apply = document.createElement("button"), message = document.createElement("p");
  apply.id = prefix + "Apply"; apply.type = "button"; apply.textContent = "Replace readings from table";
  message.role = "status"; message.id = prefix + "ImportStatus";
  panel.append(instructions, source, label, apply, message); box.append(panel);
  const fields = targets.map((target, i) => {
    const label = document.createElement("label"), input = document.createElement("input");
    label.textContent = target.location + (target.material_id ? " · " + target.material_id : "") + " · " +
      (target.reason || "prediction " + display(target.prediction) + " " + plan.unit);
    input.type = "text"; input.id = prefix + "Values" + (i + 1);
    input.autocomplete = "off"; input.maxLength = 4096;
    input.addEventListener("input", () => { independent.checked = false; reset(); });
    label.append(input); box.append(label);
    return input;
  });
  const kind = document.createElement("label");
  independent.type = "checkbox"; independent.id = prefix + "Independent"; independent.autocomplete = "off";
  independent.addEventListener("change", reset);
  const declaration = document.createElement("span");
  declaration.textContent = " These are independent readings for the same specimen, geometry, contacts and test conditions. Leave unchecked for practice.";
  kind.append(independent, declaration);
  const compare = document.createElement("button"), scope = document.createElement("p");
  compare.type = "button"; compare.id = prefix + "Compare"; compare.textContent = "Compare readings";
  let revision = 0;
  const editTable = () => {
    ++revision; reset(); independent.checked = false;
    message.textContent = paste.value ? "Apply the table or clear it to compare the entries below." : "";
    compare.disabled = !!paste.value;
    apply.disabled = !paste.value;
  };
  paste.addEventListener("input", editTable);
  apply.disabled = true;
  file.onchange = async () => {
    const selected = file.files[0];
    if (!selected) return;
    file.value = "";
    paste.value = ""; // A failed replacement must not leave the previous table ready to apply.
    editTable();
    const current = revision;
    compare.disabled = apply.disabled = true;
    message.textContent = "Reading table…";
    try {
      if (selected.size > 512 * 1024) throw Error("Choose a table of at most 512 KiB.");
      const bytes = await selected.arrayBuffer();
      if (section.coupon !== box || current !== revision) return;
      const raw = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
      if (!raw.trim()) throw Error("The table is empty.");
      paste.value = raw; editTable();
    } catch (err) {
      if (section.coupon !== box || current !== revision) return;
      editTable(); message.textContent = err.message;
    }
  };
  apply.onclick = () => {
    if (section.coupon !== box || apply.disabled) return;
    try {
      if (new Blob([paste.value]).size > 512 * 1024) throw Error("Paste at most 512 KiB.");
      const candidate = sheet.parse(paste.value);
      fields.forEach((input, i) => { input.value = candidate[i].value; });
      paste.value = ""; editTable();
      message.textContent = "Table loaded. Review the readings below before comparing.";
    } catch (err) { message.textContent = err.message + " Previous entries kept."; }
  };
  scope.className = "note";
  scope.textContent = "Differences are prediction minus reading. Each repeat counts separately. Checks and downloads use unrounded values. No uncertainty of the mean, material qualification or garment validation is inferred.";
  box.append(kind, compare, feedback, results, scope);
  compare.onclick = () => {
    if (section.coupon !== box || compare.disabled) return;
    reset();
    try {
      const result = compareCoupon(plan, targets, fields), c = result.coverage;
      const basis = independent.checked ? "Independent readings declared by user" : "Practice";
      feedback.textContent = `${basis} · ${c.compared} of ${c.planned} compared · ${c.within} within limit · ${c.outside} outside · ` +
        `${c.missing} missing · ${c.unavailable} unavailable.` +
        (c.covered_by_reading_interval === null ? "" : ` Prediction inside ${c.covered_by_reading_interval} of ${c.compared} reading intervals.`);
      link(key, results, { name: stem + "-comparison.json", mime: "application/json",
        text: text({ ...prediction, kind: "thermal_comparison", independent_readings_declared: independent.checked,
          numerical_sensitivity, ...result }) });
      const exceptions = result.trials.filter(t => t.status !== "within" || t.covered === false);
      const listing = document.createElement("div");
      const show = trials => {
        listing.replaceChildren();
        const t = table(listing, "Individual readings and differences (" + plan.unit + ") · showing " + trials.length + " of " + c.planned,
          ["Step", "Repeat", "Reading", "Prediction", "Difference", "Error limit", "In reading interval"]);
        for (const trial of trials) {
          const target = targets[trial.target - 1];
          cells(t, [target.step ?? "Steady", trial.repeat, trial.observed === null ? "Missing" : display(trial.observed),
            target.reason || display(target.prediction), trial.error === null ? "—" : display(trial.error),
            trial.status, trial.covered === null ? "—" : trial.covered ? "Yes" : "No"]);
        }
      };
      if (exceptions.length && exceptions.length < c.planned) {
        const label = document.createElement("label"), filter = document.createElement("input");
        filter.type = "checkbox"; filter.id = prefix + "Exceptions"; filter.checked = c.planned > 100;
        const caption = document.createElement("span");
        caption.textContent = " Show only missing or unavailable readings and comparisons outside the limit or reading interval (" + exceptions.length + ")";
        label.append(filter, caption);
        results.append(label);
        filter.onchange = () => show(filter.checked ? exceptions : result.trials);
        filter.onchange();
      } else show(result.trials);
      results.append(listing);
    } catch (e) { feedback.textContent = e.message; }
  };
}

// Only the boundary is held fixed. Layer order, thickness and interlayer contacts belong to the sample.
const steadyBoundary = [
  ["Area", "area_m2", "area"], ["Inside", "inside_c", "inside temperature"],
  ["Outside", "outside_c", "outside temperature"],
  ["InsideFilm", "inside_resistance_m2_k_w", "inside film"],
  ["OutsideFilm", "outside_resistance_m2_k_w", "outside film"]
];
function steadyLayerLabel(layer) {
  const state = layer.record?.structure, thickness = layer.record?.properties?.thickness;
  if (state?.compression_model !== "pressure_conditioned_scalar/1" || state.compression_pressure_pa == null || !thickness) return layer.id;
  return `${layer.id} (${state.compression_pressure_pa} Pa · ${thickness.value} ${thickness.unit})`;
}
function heatChangeRow(t, title, a, b) {
  const display = n => Number.isFinite(n) ? String(Number(n.toPrecision(7))) : "Unavailable";
  const change = b - a;
  cells(t, [title, display(a), display(b), (Number.isFinite(change) && change > 0 ? "+" : "") + display(change)]);
  return Number.isFinite(change) ? change : "";
}
function steadyComparison() {
  const box = $("steadyDifference"), keep = $("steadyKeep");
  clear(["steadyDelta"]);
  box.replaceChildren();
  const note = value => {
    const p = document.createElement("p"); p.textContent = value; box.append(p);
  };
  const current = steadyHistory?.report, prior = steadyReference?.report;
  const q = current?.request;
  keep.hidden = !current || !!q.exterior_exchange || !!q.microclimate_exterior;
  if (!current) return;
  if (keep.hidden) {
    note("To compare samples, use fixed film resistances on both runs. This result uses exterior exchange.");
    return;
  }
  keep.textContent = prior ? "Replace reference with this result" : "Keep as heat flow reference";
  if (!prior) return;
  if (prior === current) {
    keep.hidden = true;
    note("Reference kept in this tab. Choose a different sample and calculate again.");
    return;
  }
  const different = steadyBoundary.filter(([, field]) => q[field] !== prior.request[field]);
  if (different.length) {
    note("Comparison withheld. Check the " + different.map(([, , label]) => label).join(", ") + ".");
    return;
  }
  const describe = (name, run) => {
    const { layers, interface_resistance_m2_k_w: contacts } = run.request;
    note(name + " · " + layers.map(steadyLayerLabel).join(" → ") +
      (contacts.length ? " · contacts " + contacts.join(", ") + " m² K/W" : ""));
    detail(box, name + " sources and bounds", {
      request_sha256: run.request_sha256, layers: layers.map(l => ({
        id: l.id, material_sha256: l.expected_sha256, allow_estimates: l.allow_estimates,
        conditioning: l.record.thermal_response?.conditioning, thickness: l.record.properties.thickness
      })), power_bounds: run.reported_bounds, flux_bounds: run.state.reported_bounds,
      bounds_unavailable: run.bounds_unavailable
    });
  };
  describe("Reference", prior); describe("Current", current);
  if (q.layers.length === prior.request.layers.length) {
    q.layers.forEach((layer, i) => {
      const original = prior.request.layers[i];
      if (layer.expected_sha256 !== original.expected_sha256) {
        note(`Layer ${i + 1} changed · ` + (layer.id === original.id ?
          `different source record for ${layer.id}.` : `${original.id} → ${layer.id}.`));
      } else if (layer.allow_estimates !== original.allow_estimates) {
        note(`Layer ${i + 1} changed · estimate policy only.`);
      }
    });
    q.interface_resistance_m2_k_w.forEach((resistance, i) => {
      const original = prior.request.interface_resistance_m2_k_w[i];
      if (resistance !== original) note(`Contact ${i + 1}–${i + 2} changed · ${original} → ${resistance} m² K/W.`);
    });
  }
  const t = table(box, "Current minus reference", ["Quantity", "Reference", "Current", "Change"]);
  const rows = [
    ["Heat flux (W/m²)", r => r.state.flux_w_m2], ["Power (W)", r => r.power_w],
    ["Inside face (°C)", r => r.state.layer_faces_c[0][0]],
    ["Outside face (°C)", r => r.state.layer_faces_c.at(-1)[1]]
  ];
  const csv = ["quantity_and_unit,reference,current,current_minus_reference,reference_request_sha256,current_request_sha256"];
  for (const [title, read] of rows) {
    const a = read(prior), b = read(current);
    csv.push([title, a, b, heatChangeRow(t, title, a, b), prior.request_sha256, current.request_sha256].join(","));
  }
  link("steadyDelta", box, { name: "thermal-steady-changes.csv", mime: "text/csv;charset=utf-8", text: csv.join("\r\n") + "\r\n" });
  note("Positive flux goes from inside to outside. Changes use unrounded predictions. They describe the complete samples, including contacts and conditioning. They do not isolate moisture effects or establish comfort.");
}
function frozenLayerSources(parent, key, layers, inspected) {
  layers.forEach((layer, i) => {
    const source = inspected?.[i]?.source;
    if (!source) return;
    const box = document.createElement("details"), title = document.createElement("summary");
    title.textContent = `Layer ${i + 1} sources · ${steadyLayerLabel(layer)} · estimates ${layer.allow_estimates ? "allowed" : "excluded"}`;
    box.className = "frozen-layer";
    box.append(title); parent.append(box);
    const prefix = key === "steadyReference" ? "reference" : "steady";
    link(key, box, { name: `thermal-${prefix}-layer-${i + 1}.json`, mime: "application/json", text: source });
    let shown = false;
    box.addEventListener("toggle", () => {
      if (box.open && !shown) { thermalSources(box, layer.record); shown = true; }
    });
  });
}
function retainSteady(entry) {
  clear(["steadyReference"]);
  steadyReference = entry;
  comparisonLayers = copyReferenceLayers();
  const files = $("steadyReferenceFiles"), label = $("steadyReferenceLabel");
  files.replaceChildren(); label.textContent = "";
  $("steadyReferenceSources").replaceChildren();
  $("steadyReference").hidden = !entry;
  if (entry) {
    const q = entry.report.request;
    label.textContent = entry.description + ` Films inside and outside · ${q.inside_resistance_m2_k_w} and ${q.outside_resistance_m2_k_w} m² K/W.`;
    link("steadyReference", files, { name: "thermal-reference-replay.json", mime: "application/json", text: entry.frozen });
    frozenLayerSources($("steadyReferenceSources"), "steadyReference", q.layers, entry.inspectedLayers);
  }
  if (steadySource() === "comparison") {
    if (!comparisonLayers) $("steadySource").value = "stack";
    showSteadyLayers();
    if (!entry) return invalidate(["thermalSteady"], true);
  }
  steadyComparison();
  controls();
}
$("steadyKeep").onclick = () => {
  if (steadyHistory && !$("steadyKeep").hidden) retainSteady(steadyHistory);
};
$("steadyForget").onclick = () => retainSteady(null);
$("steadyRestore").onclick = () => {
  if (!steadyReference || pending || ["file", "comparison"].includes(steadySource())) return;
  for (const [id, field] of steadyBoundary) $("steady" + id).value = steadyNumber(steadyReference.report.request[field]);
  invalidate(["thermalSteady"], true);
};
function stackHeatStorage(layers, inspected) {
  let low = -Infinity, high = Infinity;
  const missing = [];
  const rows = layers.map((layer, i) => {
    const check = inspected?.[i]?.storage, interval = check?.value;
    const name = `Layer ${i + 1} · ${layer.id}`;
    if (check?.ready === true) {
      if (interval === null) return [name, "Constant model. No source interval reported."];
      if (Array.isArray(interval) && interval.length === 2 && interval.every(Number.isFinite) && interval[0] <= interval[1]) {
        low = Math.max(low, interval[0]);
        high = Math.min(high, interval[1]);
        return [name, `${interval[0]} to ${interval[1]} °C`];
      }
    }
    missing.push(i + 1);
    const message = check?.refusal?.message || "Could not verify heat storage for this frozen material.";
    const reason = message.startsWith(layer.id + ": ") ? message.slice(layer.id.length + 2) : message;
    if (reason === "missing textile property areal_density (kg/m2)") return [name, "Missing mass per area (kg/m²)."];
    if (reason === "missing textile property specific_heat (J/(kg*K))") return [name, "Missing specific heat (J/(kg·K))."];
    return [name, reason];
  });
  if (missing.length) return { rows, ready: false, message:
    `History unavailable for ${missing.length === 1 ? "layer" : "layers"} ${missing.join(", ")}. ` +
    "Check mass per area and specific heat for the same conditioned sample." };
  if (low > high) return { rows, ready: false, message: "The layers have no common starting temperature." };
  if (!Number.isFinite(low)) return { rows, ready: true, message: "Constant models. No source interval reported." };
  return { rows, ready: true, range: [low, high], message: low === high ?
    `The only common starting temperature is ${low} °C.` : `Common starting range is ${low} to ${high} °C.` };
}
function thermalSteadyResult(parent, r, storage, inspected) {
  const { request, state } = r;
  const range = values => Array.isArray(values) ? values.map(metric).join(" to ") : "Unavailable";
  const flow = table(parent, "Positive values mean heat flows from inside to outside", ["Quantity", "Calculated value"]);
  cells(flow, ["Power (W)", metric(r.power_w)]);
  cells(flow, ["Flux (W/m²)", metric(state.flux_w_m2)]);
  cells(flow, ["Sample area (m²)", metric(request.area_m2)]);
  if (r.reported_bounds) cells(flow, ["Power bounds (W)", range(r.reported_bounds.power_w)]);
  if (state.reported_bounds) cells(flow, ["Flux bounds (W/m²)", range(state.reported_bounds.flux_w_m2)]);
  const note = document.createElement("p");
  note.textContent = r.reported_bounds ?
    "Ranges use the reported property endpoints with fixed boundary conditions. They are not confidence intervals." :
    "Source bounds unavailable. " + r.bounds_unavailable.map(reason =>
      // The solver indexes from zero. Match the visible inside-to-outside list.
      reason.replace(/^layer (\d+): /, (_, index) => `Layer ${Number(index) + 1} · `)).join(" · ");
  parent.append(note);
  const faces = table(parent, "Layers from inside to outside", ["Location", "Temperature (°C)"]);
  cells(faces, ["Inside reservoir", metric(request.inside_c)]);
  request.layers.forEach((layer, i) => {
    cells(faces, [`Layer ${i + 1} · ${layer.id}`, r.temperature_domains_c[i] ?
      "Source interval " + range(r.temperature_domains_c[i]) : "Constant model. No interval reported."]);
    cells(faces, ["Inside face", metric(state.layer_faces_c[i][0])]);
    cells(faces, ["Outside face", metric(state.layer_faces_c[i][1])]);
  });
  cells(faces, ["Outside reservoir", metric(request.outside_c)]);
  const residuals = table(parent, "Maximum numerical residuals", ["Equation", "Residual"]);
  cells(residuals, ["Heat flux (W/m²)", metric(state.max_flux_residual_w_m2)]);
  cells(residuals, ["Temperature (°C)", metric(state.max_temperature_residual_c)]);
  const scope = document.createElement("p");
  scope.textContent = "This steady calculation does not establish heat storage, garment comfort or agreement with a physical test.";
  parent.append(scope);
  if (r.exterior_exchange) detail(parent, "Outside convection and radiation", r.exterior_exchange);
  if (r.microclimate_convection) detail(parent, "Estimated microclimate convection", r.microclimate_convection);
  frozenLayerSources(parent, "thermalSteady", request.layers, inspected);
  detail(parent, "Frozen layers, sources, interfaces and boundary conditions", request);
  const checks = table(parent, "Heat storage for a heating or cooling history", ["Layer", "Starting range or issue"]);
  for (const row of storage.rows) cells(checks, row);
  const status = document.createElement("p");
  status.textContent = storage.message;
  parent.append(status);
  if (storage.ready) {
    const next = document.createElement("a"); next.href = "#thermalFromSteady";
    next.textContent = "Use this stack for a heating or cooling history";
    next.onclick = () => {
      $("thermalFromSteady").checked = true;
      invalidate(["thermalHistory"], true);
    };
    parent.append(next);
  }
  return { schema: r.schema, request_sha256: r.request_sha256, area_m2: request.area_m2,
    inside_c: request.inside_c, outside_c: request.outside_c, model: r.model, exterior_model: r.exterior_model,
    not_simulated: r.not_simulated, comfort_claim: r.comfort_claim, empirical_validation_claim: r.empirical_validation_claim };
}
function thermalPointResult(parent, r) {
  const properties = table(parent, "Source-qualified thermal properties", ["Quantity", "Value", "Unit"]);
  cells(properties, ["Material temperature", metric(r.temperature_c), "°C"]);
  cells(properties, ["Effective sheet resistance", metric(r.resistance_m2_k_w), "m² K/W"]);
  cells(properties, ["Areal heat capacity", metric(r.areal_heat_capacity_j_m2_k), "J/(m² K)"]);
  cells(properties, ["Common source temperature interval", Array.isArray(r.temperature_domain_c) ?
    r.temperature_domain_c.map(metric).join(" to ") : "Not reported for this model", "°C"]);
  const note = document.createElement("p");
  note.textContent = "These properties describe the selected dry material at the stated temperature. " +
    "A source-qualified property value does not establish garment warmth or comfort. Keep the frozen selection with the reported temperature to replay this point.";
  parent.append(note);
  detail(parent, "Material observations, thermal laws and source conditions", r.material);
  return { schema: r.schema, material_id: r.selection?.id, material_sha256: r.material?.sha256,
    allow_estimates: r.selection?.allow_estimates, model: r.model,
    uncertainty_propagated: r.uncertainty_propagated, comfort_claim: r.comfort_claim,
    empirical_validation_claim: r.empirical_validation_claim };
}
function refinementResults(parent, comparisons) {
  const note = document.createElement("p");
  note.textContent = "Changes are refined minus original at the same duration. Peak temperature change keeps its sign at the largest absolute difference across matching cell centres and retained times. These differences measure numerical sensitivity only.";
  parent.append(note);
  for (const trial of comparisons) {
    const title = trial.axis === "time" ? "Half time step" : "Three times the cells per layer";
    if (trial.refusal) {
      const refusal = document.createElement("p");
      refusal.textContent = `${title} refused. ${trial.refusal}`;
      parent.append(refusal);
      continue;
    }
    const t = table(parent, `${title} · ${trial.step} s · ${trial.cells} cells per layer`, ["Quantity", "Change"]);
    cells(t, [`Temperature (°C) at ${trial.peak.time} s, original cell ${trial.peak.cell}`, metric(trial.peak.delta)]);
    ["Incoming energy (J)", "Outgoing energy (J)", "Stored energy (J)"].forEach((label, i) =>
      cells(t, [label, metric(trial.energy[i])]));
  }
}
function temperatureProfile(parent, report, cell, chooseCell) {
  const figure = document.createElement("figure"), caption = document.createElement("figcaption");
  const canvas = document.createElement("canvas"), ctx = canvas.getContext("2d");
  if (!ctx) return () => {};
  const trace = report.trace, start = trace[0].temperature_c, count = start.length;
  // The scale is fixed for this entire run. Width denotes cell order, not physical thickness.
  let span = 0;
  for (const sample of trace) for (let j = 0; j < count; j++) {
    span = Math.max(span, Math.abs(sample.temperature_c[j] - start[j]));
  }
  figure.className = "thermal-profile";
  caption.textContent = "Temperature change from the start · inside to outside";
  canvas.width = 1024; canvas.height = 310;
  const label = document.createElement("label"), slider = document.createElement("input");
  const stamp = document.createElement("output"), key = document.createElement("small");
  label.textContent = "Retained time";
  slider.type = "range"; slider.min = "0"; slider.max = String(trace.length - 1);
  slider.step = "1"; slider.value = slider.max; label.append(slider);
  key.textContent = (span ? `Fixed scale ±${Number(span.toPrecision(5))} °C. Above the line is warmer, below is cooler. ` :
    "No temperature change. ") + "Equal cell widths show order only. Select a bar to inspect its cell.";
  figure.append(caption, canvas, key, label, stamp); parent.append(figure);
  function draw() {
    const row = trace[Number(slider.value)], selected = Number(cell.value) - 1;
    const w = canvas.width / count, mid = canvas.height / 2;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const line = (x, y, endX, endY, color, width) => {
      ctx.strokeStyle = color; ctx.lineWidth = width; ctx.beginPath();
      ctx.moveTo(x, y); ctx.lineTo(endX, endY); ctx.stroke();
    };
    line(0, mid, canvas.width, mid, "#93887b", 2);
    for (let j = 0; j < count; ++j) {
      const x = (j + 0.5) * w, delta = row.temperature_c[j] - start[j];
      const y = mid - (span ? delta / span : 0) * (mid - 10);
      if (j && j % report.model.cells_per_layer === 0) line(j * w, 0, j * w, canvas.height, "#93887b", 2);
      line(x, mid, x, y, delta > 0 ? "#b95a32" : "#26847e", w * 0.85);
      if (j === selected) line(x - w * 0.43, y, x + w * 0.43, y, "#aa7a19", 8);
    }
    const time = `${row.time_seconds} s`;
    slider.ariaValueText = time;
    stamp.textContent = Number.isInteger(selected) && selected >= 0 && selected < count ?
      `${time} · layer ${Math.floor(selected / report.model.cells_per_layer) + 1}, cell ${selected + 1} · ${metric(row.temperature_c[selected])} °C` :
      `${time} · Choose a cell below.`;
    canvas.ariaLabel = caption.textContent + ". " + stamp.textContent;
  }
  canvas.addEventListener("click", event => {
    const index = Math.floor(event.offsetX * count / canvas.clientWidth);
    if (index >= 0 && index < count) { cell.value = String(index + 1); chooseCell(); }
  });
  slider.addEventListener("input", draw);
  return draw;
}
const historyConditions = [
  ...steadyBoundary.map(([, field, label]) => [field, label]),
  ["initial_temperature_c", "starting temperature"], ["cells_per_layer", "cells per layer"],
  ["step_seconds", "time step"], ["steps", "step count"], ["record_every", "recording interval"]
];
function historySample(r) {
  // Keep the Rust replay bytes. Only boundary quantities can be compared across
  // different stacks. The same cell number can lie at a different depth.
  const q = JSON.parse(r.replay_request_json);
  if (r.exterior_exchange || q.exterior_exchange || q.microclimate_exterior) return null;
  const layers = q.layers.map(l => steadyLayerLabel(l) + " · " + l.expected_sha256.slice(0, 12) +
    (l.allow_estimates ? " (estimates allowed)" : ""));
  const contacts = q.interface_resistance_m2_k_w;
  return {
    frozen: r.replay_request_json,
    reversible: layers.length > 1,
    stack: layers.join(" → ") + (contacts.length ? " · contacts " + contacts.join(", ") + " m² K/W" : ""),
    conditions: Object.fromEntries(historyConditions.map(([key]) => [key, q[key]])),
    incoming: r.incoming_energy_j, outgoing: r.outgoing_energy_j, stored: r.stored_energy_change_j,
    trace: r.trace.map(s => [s.time_seconds, s.inside_heat_w, s.outside_heat_w, s.stored_energy_change_j])
  };
}
function compareHistories() {
  const box = $("historyDifference"), keep = $("historyKeep");
  const prior = historyReference, current = currentHistory;
  clear(["historyDelta"]);
  box.replaceChildren();
  keep.hidden = !current || prior === current;
  keep.textContent = prior ? "Replace history reference with this run" : "Keep as heating and cooling reference";
  if (!prior || prior === current || !current) return;
  const note = value => {
    const p = document.createElement("p"); p.textContent = value; box.append(p);
  };
  const different = historyConditions.filter(([key]) => prior.conditions[key] !== current.conditions[key]);
  if (different.length) {
    note("Comparison withheld. Check the " + different.map(([, label]) => label).join(", ") + ".");
    return;
  }
  const a = prior.trace, b = current.trace;
  if (a.length !== b.length || a.some(([time], i) => time !== b[i][0])) {
    note("Comparison withheld. The retained times differ.");
    return;
  }
  note("Current · " + current.stack);
  const headings = ["Quantity", "Reference", "Current", "Change"];
  const energy = table(box, `Current minus reference over ${b.at(-1)[0]} s`, headings);
  heatChangeRow(energy, "Energy entering from inside (J)", prior.incoming, current.incoming);
  heatChangeRow(energy, "Energy leaving to outside (J)", prior.outgoing, current.outgoing);
  heatChangeRow(energy, "Change in stored energy (J)", prior.stored, current.stored);

  const label = document.createElement("label"), slider = document.createElement("input");
  const point = document.createElement("div");
  label.textContent = "Compare at retained time";
  // Time zero reports temperature only. Offer recorded power readings, initially the last.
  slider.type = "range"; slider.min = "1"; slider.max = String(b.length - 1);
  slider.step = "1"; slider.value = slider.max;
  label.append(slider); box.append(label, point);
  const render = () => {
    const i = Number(slider.value);
    point.replaceChildren();
    slider.ariaValueText = b[i][0] + " s";
    const t = table(point, "At " + slider.ariaValueText, headings);
    heatChangeRow(t, "Inside power (W)", a[i][1], b[i][1]);
    heatChangeRow(t, "Outside power (W)", a[i][2], b[i][2]);
    heatChangeRow(t, "Stored since start (J)", a[i][3], b[i][3]);
  };
  slider.addEventListener("input", render);
  render();
  note("Positive power flows from inside to outside. Negative storage means cooling. The initial state has no power reading. Changes use unrounded values. Check numerical sensitivity before interpreting small differences between these whole-stack predictions.");
  const columns = ["inside_w", "outside_w", "stored_change_j"];
  const csv = [["time_s", ...columns.flatMap(k => ["reference_" + k, "current_" + k, "delta_" + k])].join(",")];
  for (let i = 0; i < b.length; i++) {
    const row = [b[i][0]];
    for (let j = 1; j <= columns.length; j++) {
      if (i === 0) { row.push("", "", ""); continue; }
      const delta = b[i][j] - a[i][j];
      row.push(a[i][j], b[i][j], Number.isFinite(delta) ? delta : "");
    }
    csv.push(row.join(","));
  }
  link("historyDelta", box, { name: "thermal-history-changes.csv", mime: "text/csv;charset=utf-8", text: csv.join("\r\n") + "\r\n" });
}
function retainHistory(entry) {
  clear(["historyReference"]);
  historyReference = entry;
  const files = $("historyReferenceFiles");
  files.replaceChildren();
  $("historyReference").hidden = !entry;
  $("historyReferenceLabel").textContent = "";
  if (entry) {
    const q = entry.conditions;
    $("historyReferenceLabel").textContent = entry.stack +
      `. ${q.area_m2} m², inside ${q.inside_c} °C, outside ${q.outside_c} °C. Films ${q.inside_resistance_m2_k_w} and ${q.outside_resistance_m2_k_w} m² K/W. ` +
      `Start at ${q.initial_temperature_c} °C. ${q.cells_per_layer} cells per layer, ${q.steps} steps of ${q.step_seconds} s, recording interval ${q.record_every} step${q.record_every === 1 ? "" : "s"}.`;
    link("historyReference", files, { name: "thermal-history-reference-replay.json", mime: "application/json", text: entry.frozen });
  }
  compareHistories();
}
function changeHistoryReference(entry) {
  retainHistory(entry);
  if ($("thermalFromReverse").checked) {
    if (!entry) {
      $("thermalFromReverse").checked = false;
      $("thermalFromFile").checked = true;
    }
    // The source of the reversed run changed, even if its controls did not.
    invalidate(["thermalHistory"], true);
  } else controls();
}
$("historyKeep").onclick = () => {
  if (currentHistory && !$("historyKeep").hidden) changeHistoryReference(currentHistory);
};
$("historyForget").onclick = () => changeHistoryReference(null);
function thermalHistoryResult(parent, r, refinements) {
  const profile = document.createElement("div");
  parent.append(profile);
  const energy = table(parent, "Signed heat and stored energy", ["Quantity", "Value"]);
  for (const [label, key, unit] of [
    ["Incoming energy at the inside boundary", "incoming_energy_j", "J"],
    ["Outgoing energy at the outside boundary", "outgoing_energy_j", "J"],
    ["Stored energy change", "stored_energy_change_j", "J"],
    ["Largest absolute step energy-balance error", "largest_step_energy_balance_error_j", "J"],
    ["Steady heat through the same network", "steady_heat_w", "W"]
  ]) cells(energy, [`${label} (${unit})`, metric(r[key])]);
  if (r.exterior_exchange) {
    const exterior = table(parent, "Qualified exterior convection and radiation", ["Quantity", "Value", "Unit"]);
    for (const [label, key, unit] of [["Convective energy", "convective_energy_j", "J"],
      ["Radiative energy", "radiative_energy_j", "J"], ["Steady convective heat", "steady_convective_heat_w", "W"],
      ["Steady radiative heat", "steady_radiative_heat_w", "W"]]) cells(exterior, [label, metric(r.exterior_exchange[key]), unit]);
    detail(parent, "Exterior observations and boundary conditions", r.exterior_exchange);
  }
  microclimateConvectionDetails(parent, "Transient exterior", r);
  if (refinements) refinementResults(parent, refinements);
  const note = document.createElement("p");
  note.textContent = "Boundary heat keeps its native sign; cooling can produce negative stored energy and reversed heat flow. " +
    "The initial sample has no reported boundary power or accumulated energy. A small energy residual checks numerical balance, not measured material accuracy. " +
    (r.accuracy_note || "");
  parent.append(note);
  const trace = r.trace || [], count = r.steady_temperature_c?.length || 0;
  if (trace.length && count) {
    const label = document.createElement("label"), cell = document.createElement("input"), state = document.createElement("p");
    label.textContent = `Inspect thermal cell (1–${count}, ordered from inside to outside)`;
    cell.type = "number"; cell.min = "1"; cell.max = String(count); cell.step = "1"; cell.value = "1";
    const draw = temperatureProfile(profile, r, cell, () => render());
    label.append(cell); profile.append(label, state);
    const measure = document.createElement("select");
    if (Number.isFinite(trace[1]?.inside_mean_flux_w_m2)) {
      const mode = document.createElement("label");
      mode.textContent = "Boundary readings in the table";
      measure.id = "historyBoundary";
      for (const [value, title] of [["heat_w", "Power at step end (W)"], ["flux_w_m2", "Heat flux at step end (W/m²)"],
        ["mean_flux_w_m2", "Mean heat flux since the previous sample (W/m²)"]]) {
        const option = document.createElement("option");
        option.value = value; option.textContent = title; measure.append(option);
      }
      mode.append(measure); parent.append(mode);
    }
    const scroll = document.createElement("div"); scroll.className = "thermal-samples"; parent.append(scroll);
    const samples = table(scroll, "Retained heating / cooling samples", ["Time (s)", "Selected cell temperature (°C)",
      "Inside boundary heat (W)", "Outside boundary heat (W)", "Stored energy change (J)"]);
    samples.className = "history-samples";
    const body = document.createElement("tbody"); samples.append(body);
    const navigation = document.createElement("div"), position = document.createElement("p");
    const buttons = ["First samples", "Previous samples", "Next samples", "Final samples"].map(title => {
      const button = document.createElement("button"); button.type = "button"; button.textContent = title;
      navigation.append(button); return button;
    });
    parent.append(navigation, position);
    const pageSize = 50, lastPage = Math.floor((trace.length - 1) / pageSize); let page = 0;
    const render = () => {
      draw();
      body.replaceChildren();
      const selected = Number(cell.value) - 1;
      if (!cell.value.trim() || !Number.isInteger(selected) || selected < 0 || selected >= count) {
        state.textContent = `Choose a whole cell number from 1 to ${count}.`; position.textContent = ""; return;
      }
      const layer = Math.floor(selected / r.model.cells_per_layer), material = r.model.layers[layer];
      state.textContent = `Cell ${selected + 1}; layer ${layer + 1}: ${material?.authored?.id || "Unknown"}. ` +
        `Initial ${metric(trace[0].temperature_c?.[selected])} °C; final ${metric(trace.at(-1).temperature_c?.[selected])} °C; ` +
        `steady ${metric(r.steady_temperature_c[selected])} °C.`;
      const start = page * pageSize, end = Math.min(trace.length, start + pageSize);
      const quantity = measure.value || "heat_w", mean = quantity === "mean_flux_w_m2";
      const heads = samples.children[1].children;
      heads[0].textContent = mean ? "Interval (s)" : "Time (s)";
      const unit = mean ? "mean flux (W/m²)" : quantity === "flux_w_m2" ? "flux (W/m²)" : "boundary heat (W)";
      heads[2].textContent = "Inside " + unit;
      heads[3].textContent = "Outside " + unit;
      for (let i = start; i < end; i++) {
        const sample = trace[i];
        const time = mean && i ? `${metric(sample.interval_start_seconds)}–${metric(sample.time_seconds)}` : metric(sample.time_seconds);
        const row = cells(body, [time, metric(sample.temperature_c?.[selected]), metric(sample["inside_" + quantity]),
          metric(sample["outside_" + quantity]), metric(sample.stored_energy_change_j)]);
        for (let j = 0; j < heads.length; j++) row.children[j].title = heads[j].textContent;
      }
      position.textContent = `Samples ${start + 1}–${end} of ${trace.length}. Every retained sample remains in the exact report download.`;
      buttons[0].disabled = buttons[1].disabled = page === 0;
      buttons[2].disabled = buttons[3].disabled = page === lastPage;
    };
    cell.addEventListener("input", render);
    measure.addEventListener("change", render);
    buttons[0].onclick = () => { page = 0; render(); };
    buttons[1].onclick = () => { page = Math.max(0, page - 1); render(); };
    buttons[2].onclick = () => { page = Math.min(lastPage, page + 1); render(); };
    buttons[3].onclick = () => { page = lastPage; render(); };
    render();
  }
  detail(parent, "Frozen layers, thermal laws and source conditions", r.model);
  return { schema: r.schema, area_m2: r.area_m2, inside_c: r.inside_c, outside_c: r.outside_c,
    inside_resistance_m2_k_w: r.inside_resistance_m2_k_w, outside_resistance_m2_k_w: r.outside_resistance_m2_k_w,
    cells_per_layer: r.model?.cells_per_layer, temperature_domain_c: r.model?.temperature_domain_c,
    step_seconds: r.step_seconds, steps: r.steps, record_every: r.record_every,
    final_time_seconds: trace.at(-1)?.time_seconds, retained_samples: trace.length,
    ...(Object.hasOwn(r, "microclimate_convection") ? {
      microclimate_convection: r.microclimate_convection,
      ...(typeof r.exterior_model === "string" ? { exterior_model: r.exterior_model } : {})
    } : {}),
    comfort_claim: r.comfort_claim, empirical_validation_claim: r.empirical_validation_claim,
    scope: "Dry one-dimensional layers with prescribed boundaries; no garment comfort, moisture or transient seam storage." };
}
function pressureResult(r, files) {
  const { input, pressure_range_pa: [low, high], material: { properties } } = r;
  if (!pressureSource) {
    // Always retarget the validated original, never the incomplete conditioned record.
    pressureSource = { raw: files.find(f => f.name === "compression-request.json").text };
    $("pressureSpecimen").textContent = `${input.specimen} · ${input.loading_branch}`;
    $("pressureBasis").textContent = `${input.conditioning}. ${low}–${high} Pa. ` +
      (input.allow_estimates ? "The file allows interpolation between samples." : "Exact sample pressures only.");
    const choices = $("pressureChoice");
    choices.replaceChildren();
    const add = (value, label) => {
      const option = document.createElement("option");
      option.value = value; option.textContent = label; choices.append(option);
    };
    add("original", `${input.pressure_pa} Pa · original request`);
    input.samples.forEach((sample, i) => add(steadyNumber(sample.pressure_pa), `${sample.pressure_pa} Pa · sample ${i + 1}`));
    if (input.allow_estimates) add("custom", "Enter a pressure within the range");
    choices.value = "original";
    $("pressureTarget").min = low; $("pressureTarget").max = high; $("pressureTarget").value = "";
  }
  pressureSource.selection = r.selection_json;
  $("pressureStatus").textContent = `${input.pressure_pa} Pa · ` +
    (r.interpolated ? `interpolated between ${r.bracket_pa.join(" and ")} Pa` : "exact sample pressure");
  const describe = q => `${q.value} ${q.unit} · ${q.evidence}`;
  $("pressureThickness").textContent = "Thickness · " + describe(properties.thickness);
  $("pressureTransport").textContent = properties.thermal_resistance ? "Sheet resistance · " + describe(properties.thermal_resistance) :
    properties.thermal_conductivity ? "Conductivity · " + describe(properties.thermal_conductivity) : "No qualified thermal transport.";
  $("pressureHeat").hidden = !r.inspection.capabilities.steady_conduction?.ready;
}
function compressionHistoryResult(parent, r) {
  const controlled = r.schema === "ftx-compressed-thermal-history-report/3";
  const controls = controlled ? r.input.legs.flatMap(leg => leg.holds.map(hold => hold.control)) : [];
  const t = table(parent, "Compression and heat history — chronological holds", ["Time (s)",
    ...(controlled ? ["Prescribed boundary"] : []), "Pressure (Pa)",
    "Gap (m)", "Cell temperatures (°C)", "Cumulative external work (J)", "Cumulative entering heat (J)",
    "Cumulative leaving heat (J)", "Stored energy change (J)", "Heat balance error (J)"]);
  for (const [index, step] of r.steps.entries()) {
    const control = controls[index];
    const boundary = control?.kind === "pressure" ? `Pressure: ${metric(control.pressure_pa)} Pa` :
      control?.kind === "normal_force" ? `Plate load: ${metric(control.normal_force_n)} N` :
      control?.kind === "gap" ? `Gap: ${metric(control.gap_m)} m` : "Unavailable";
    cells(t, [metric(step.elapsed_s), ...(controlled ? [boundary] : []), metric(step.pressure_pa), metric(step.thickness_m),
      step.temperature_c.map(metric).join(", "), metric(step.cumulative_external_work_j),
      metric(step.cumulative_inside_heat_j), metric(step.cumulative_outside_heat_j),
      metric(step.cumulative_stored_change_j), metric(step.cumulative_heat_balance_error_j)]);
  }
  const note = document.createElement("p");
  note.textContent = "External mechanical work is separate from sensible heat; no work-to-heat conversion is inferred. " +
    (controlled ? "Each hold prescribes pressure, plate load or gap. Plate loads use the stack’s fixed contact area. " : "") +
    "Temperatures follow the same material cells across qualified branch changes. A final material selection does not save this temperature state; keep the full history report.";
  parent.append(note);
  if (r.transitions) detail(parent, "Source-qualified branch transitions", r.transitions);
  if (r.input?.adaptive) {
    const integration = table(parent, "Adaptive thermal integration — local estimates and charged work",
      ["Time (s)", "Accepted half steps", "Rejected trials", "Charged cell solves", "Cumulative cell solves", "Largest local error ratio"]);
    for (const step of r.steps) {
      const d = step.integration;
      cells(integration, [metric(step.elapsed_s), metric(d.accepted_substeps), metric(d.rejected_trials),
        metric(d.cell_solves), metric(d.cumulative_cell_solves), metric(d.max_accepted_error_ratio)]);
    }
    const scope = document.createElement("p");
    scope.textContent = "Boundary heat sums actual accepted half steps. Local temperature and signed heat error estimates are not global accuracy or confidence bounds. " +
      "Charged work includes rejected trials and continues across holds and branch changes. Spatial error and measured material qualification remain separate.";
    parent.append(scope);
    detail(parent, "Declared adaptive thermal policy", r.input.adaptive);
  }
  return { selected_layer: r.chosen_layer_id, holds: r.steps.length, branch_transitions: r.transitions?.length || 0,
    input_sha256: r.input_sha256, reference_mass_kg: r.final_compression.reference_mass_kg,
    initial_preparation_work_j: r.initial_compression.external_work_j, no_claim: r.no_claim,
    next: "Review the final selected layer's capabilities, then assign it above. Download all final layers and the complete history below." };
}
function vaporResult(parent, r) {
  if (r.schema === "ftx-vapor-coverage-history-report/1") {
    vaporHistoryResult(parent, "Replay", r, "Available");
    return { schema: r.schema, request_sha256: r.request_sha256, path_sha256: r.path_sha256,
      integration: r.integration, latent_heat_coupled: r.latent_heat_coupled,
      ...(r.wet_film ? { body_wet_film: "Available", textile_temperature_coupled: r.wet_film.textile_temperature_coupled } : {}),
      physical_validation_claim: r.physical_validation_claim,
      next: "Download the exact report, original input and frozen replay request. Replay it in this panel without a body model." };
  }
  if (r.schema === "ftx-vapor-coverage-report/1") {
    const totals = table(parent, "Layered vapor coverage", ["Quantity", "Value", "Unit"]);
    for (const [label, name, unit] of [
      ["Covered body area", "covered_area_m2", "m²"],
      ["Uncovered body area — transfer unknown", "uncovered_area_m2", "m²"],
      ["Covered potential heat flow", "covered_potential_heat_flow_w", "W"],
      ["Covered potential water flow", "covered_potential_mass_flow_kg_s", "kg/s"]
    ]) cells(totals, [label, vaporMetric(r.coverage, name), unit]);
    vaporBoundsNote(parent, r.coverage);
    detail(parent, "Ordered layers, pressure profiles and source conditions", r.coverage.regions);
    detail(parent, "Projection and boundary assumptions", { projection: r.projection, request: r.request });
    return { schema: r.schema, request_sha256: r.request_sha256, physical_validation_claim: r.physical_validation_claim,
      scope: "Potential transfer through covered regions only; uncovered transfer and moisture availability remain unknown." };
  }
  const note = document.createElement("p");
  note.textContent = "Potential steady transfer through the declared series of vapor resistances. " +
    "Boundary vapor pressures, film resistances, area and latent heat are supplied assumptions. " +
    "This does not establish available sweat, actual evaporative cooling, condensation, garment comfort or a coupled dry/wet heat history. " +
    (r.mixed_protocols ? "Different reported source protocols were explicitly admitted. " : "Reported layer protocols match. ") +
    "Source measurement conditions remain attached to each layer; they are not an operating range for this model.";
  parent.append(note);
  const totals = table(parent, "Potential vapor and latent heat exchange", ["Quantity", "Value", "Unit"]);
  for (const [label, name, unit] of [
    ["Total vapor resistance", "total_resistance_m2_pa_w", "m²·Pa/W"],
    ["Boundary vapor pressure difference", "pressure_difference_pa", "Pa"],
    ["Potential latent heat flux", "potential_heat_flux_w_m2", "W/m²"],
    ["Potential latent heat flow", "potential_heat_flow_w", "W"],
    ["Potential water mass flux", "potential_mass_flux_kg_m2_s", "kg/(m²·s)"],
    ["Potential water mass flow", "potential_mass_flow_kg_s", "kg/s"],
    ["Inside film pressure drop", "inside_film_pressure_drop_pa", "Pa"],
    ["Outside film pressure drop", "outside_film_pressure_drop_pa", "Pa"]
  ]) cells(totals, [label, vaporMetric(r, name), unit]);
  vaporBoundsNote(parent, r);
  const layers = table(parent, "Layer resistances and vapor pressure drops — inside to outside",
    ["Layer", "Material", "Ret (m²·Pa/W)", "Inside pressure (Pa)", "Outside pressure (Pa)", "Drop (Pa)", "Evidence"]);
  for (const row of r.layers) {
    cells(layers, [row.key, row.selection.id, metric(row.observation.value) +
      (row.observation.bounds ? `; source bounds [${row.observation.bounds.map(metric).join(", ")}]` : ""), metric(row.inside_pressure_pa),
      metric(row.outside_pressure_pa), metric(row.pressure_drop_pa), row.observation.evidence]);
    detail(parent, `${row.key}: measurement method, conditions and exact source`, row);
  }
  detail(parent, "Declared boundary conditions and effective model", { request: r.request, effective_model: r.effective_model });
  return { schema: r.schema, request_sha256: r.request_sha256, mixed_protocols: r.mixed_protocols,
    physical_validation_claim: r.physical_validation_claim, notes: r.notes,
    next: "Download the exact report, original input and frozen replay request to repeat this calculation." };
}
function vaporSurfaceResult(parent, r) {
  const note = document.createElement("p");
  note.textContent = "Independent sheet potentials use each piece's current draped area and retained vapor resistance. " +
    "Overlapping sheets are evaluated independently. These totals do not establish body coverage, available sweat, " +
    "actual wearer evaporation or latent cooling of the dry-heat model.";
  parent.append(note);
  const totals = table(parent, "Potential transfer on current cloth geometry", ["Quantity", "Value", "Unit"]);
  totals.className = "vapor-totals";
  for (const [label, name, unit] of [
    ["Current cloth area", "area_m2", "m²"],
    ["Potential latent heat flow", "potential_heat_flow_w", "W"],
    ["Potential water mass flow", "potential_mass_flow_kg_s", "kg/s"]
  ]) cells(totals, [label, vaporMetric(r, name, exchangeValue), unit]);
  vaporBoundsNote(parent, r);
  const pieces = table(parent, "Independent piece potentials", ["Piece", "Area (m²)", "Potential heat (W)", "Potential water (kg/s)"]);
  pieces.className = "vapor-pieces";
  for (const row of r.pieces) cells(pieces, [row.instance, exchangeValue(row.area_m2),
    vaporMetric(row, "potential_heat_flow_w", exchangeValue), vaporMetric(row, "potential_mass_flow_kg_s", exchangeValue)]);
  detail(parent, "Original resistance observations, boundaries and source protocols", r.columns);
  return { schema: r.schema, model_sha256: r.model_sha256, request_sha256: r.request_sha256,
    scope: r.scope, physical_validation_claim: r.physical_validation_claim,
    next: "Download the complete report, frozen replay, original conditions and retained drape below." };
}
function treatmentResult(parent, r) {
  const transitions = r.schema === "ftx-pattern-treatment-report/1" ? Object.entries(r.transitions) : [[r.input.specimen, r]];
  const rows = table(parent, "Source-qualified dimensional change", ["Specimen / transition", "Cycles",
    "Warp / wale remaining length", "Weft / course remaining length", "Area ratio", "Unsupported post-treatment properties"]);
  for (const [name, transition] of transitions) {
    cells(rows, [name, metric(transition.input.cycles), metric(transition.stretch[0]),
      metric(transition.stretch[1]), metric(transition.area_scale),
      [...transition.properties_no_longer_available, ...transition.responses_no_longer_available].join(", ") || "No original field lost"]);
    detail(parent, `${name}: exact process, conditioning, observations and before/after materials`, transition);
  }
  if (r.seams_after) {
    const seams = table(parent, "Seam compatibility after dimensional change", ["Seam", "Before", "After", "Length mismatch (mm)"]);
    for (const [i, row] of r.seams_after.entries()) cells(seams,
      [row.seam, r.seams_before[i]?.status ?? "Unknown", row.status, metric(row.residual_mm)]);
  }
  return { schema: r.schema, mode: r.mode, source_pattern_sha256: r.source_pattern_sha256,
    pattern_sha256: r.pattern_sha256, input_sha256: r.input_sha256,
    scope: r.scope || "Measured free dimensional change between two explicit material states; no old property is inherited.",
    next: r.pattern_json ? "Review the seam checks and downloads, then use the derived pattern to recompute fit, drape and manufacturing." :
      "Download the exact material selections or use this transition in a piece-treatment request." };
}
function sewingWorkholding(parent, plan, label = "Selected sewing plan") {
  if (plan?.production?.parallel || plan?.production?.routing) return;
  const report = plan?.production?.workholding;
  if (!report) return;
  const replaced = plan.production.ordering?.baseline_replaced === true;
  const resources = table(parent, `${label}: finite fixture inventory`,
    ["Resource", "Available units", replaced ? "Feasible baseline peak" : "Original order peak", "Selected order peak"]);
  for (const resource of report.resources) cells(resources, [resource.id, metric(resource.capacity),
    metric(report.baseline.peak_occupancy[resource.id]), metric(report.selected.peak_occupancy[resource.id])]);
  const occupancy = values => Object.entries(values).map(([id, units]) => `${id}: ${metric(units)}`).join("; ");
  const timeline = table(parent, `${label}: selected fixture occupancy`,
    ["Operation", "Occupied before", "Acquired before start", "Occupied during", "Released after completion", "Occupied after"]);
  for (const step of report.selected.operations) cells(timeline, [step.operation,
    occupancy(step.occupied_before), step.acquired.join(", ") || "None", occupancy(step.occupied_during),
    step.released.join(", ") || "None", occupancy(step.occupied_after)]);
  const note = document.createElement("p");
  note.textContent = "The complete selected order respects the declared finite fixture inventory. " +
    (replaced ? "The original copy order could not satisfy the declared fixtures or lifecycle prerequisites; a complete feasible replacement baseline was found within the same search budget. " : "") +
    "Each garment acquires its units before the named operation starts and releases them after the named operation completes. " +
    "The inventory and holds are tied to the exact machine configuration and admitted material/process qualifications. " +
    "Fixture geometry, seam access, handling duration and hardware execution remain unvalidated.";
  parent.append(note);
  detail(parent, `${label}: fixture source, qualification locks and both complete timelines`, {
    policy: plan.options?.production?.workholding, report });
}
function sewingHandling(parent, plan, label = "Selected sewing plan") {
  if (plan?.production?.parallel || plan?.production?.routing) return;
  const report = plan?.production?.handling;
  if (!report) return;
  const timing = plan.production.ordering?.handling_timing;
  const totals = table(parent, `${label}: serial production durations`,
    ["Schedule", "Feed (s)", "Setup (s)", "Handling (s)", "Modeled production (s)"]);
  const baselineLabel = plan.production.ordering?.baseline_replaced ? "Feasible replacement baseline" : "Original dependency order";
  for (const [name, prefix] of [[baselineLabel, "baseline"], ["Selected order", "selected"]]) {
    const setup = plan.production.ordering?.timing?.[`${prefix}_setup_milliseconds`];
    const handling = timing?.[`${prefix}_handling_milliseconds`];
    cells(totals, [name, metric(plan.production.feed_seconds),
      metric(typeof setup === "number" ? setup / 1000 : null),
      metric(typeof handling === "number" ? handling / 1000 : null),
      metric(timing?.[`${prefix}_modeled_production_seconds`])]);
  }
  const transitions = table(parent, `${label}: selected garment handling`,
    ["Previous operation", "Next operation", "Handling (ms)"]);
  for (const step of report.selected?.steps || []) cells(transitions,
    [step.from ?? "Initial loading", step.to ?? "Final unloading", metric(step.milliseconds)]);
  const note = document.createElement("p");
  note.textContent = "The selected order includes independently qualified initial loading, operation transitions and final unloading. " +
    "Same-garment and different-garment transitions have explicit durations; retaining a needle/thread setup does not imply zero handling. " +
    "Feed, setup and handling are serial, nonoverlapping phases in this declared model. A joint optimum does not prove the setup-only minimum. " +
    "The result remains conditional on the supplied timings and constraints; it does not qualify undeclared work, concurrent machines or hardware execution.";
  parent.append(note);
  detail(parent, `${label}: handling evidence, exact qualifications and complete timelines`,
    { policy: plan.options?.production?.handling, report, timing });
}
function sewingSharedWorkholding(parent, plan, label) {
  const report = plan.production.parallel.shared_workholding;
  if (!report) return;
  const inventory = table(parent, `${label}: shared fixture pools`,
    ["Pool", "Available units", "Baseline peak", "Selected peak", "Held after completion"]);
  for (const resource of report.resources) cells(inventory, [resource.id, metric(resource.capacity),
    metric(report.baseline?.peak_occupancy?.[resource.id]), metric(report.selected?.peak_occupancy?.[resource.id]),
    metric(report.selected?.final_occupancy?.[resource.id])]);
  const bindings = table(parent, `${label}: cell fixtures using shared inventory`,
    ["Cell", "Local fixture resource", "Shared pool"]);
  for (const binding of report.bindings) cells(bindings, [binding.cell, binding.resource, binding.pool]);
  const holds = table(parent, `${label}: selected shared fixture reservations`,
    ["Pool", "Cell", "Global garment copy", "Local hold", "Units", "Acquire operation", "Release operation",
      "Held from (s)", "Available again (s)"]);
  for (const hold of report.selected?.holds || []) cells(holds, [hold.pool, hold.cell, metric(hold.copy),
    hold.hold, metric(hold.units), hold.acquire, hold.release,
    metric(typeof hold.acquired_at_milliseconds === "number" ? hold.acquired_at_milliseconds / 1000 : null),
    metric(typeof hold.released_at_milliseconds === "number" ? hold.released_at_milliseconds / 1000 : null)]);
  const note = document.createElement("p");
  note.textContent = "These cells share the declared finite fixture inventory. Units are reserved before handling starts, " +
    "remain held through intervening operations and waits, and become available at the release operation's feed completion. " +
    "A release can supply an acquisition at the same instant. The qualified protocol includes pool access and return in cell handling. " +
    "The computed allocation respects pool capacities; physical pool access, garment transfers and hardware execution still require their own qualification.";
  parent.append(note);
  detail(parent, `${label}: shared pool source, exact cell locks and both reservation histories`, {
    policy: plan.options?.production?.parallel?.shared_workholding, report });
}
function sewingRoutedTransferPool(parent, routing, label) {
  const report = routing.transfer_pool;
  if (!report) return;
  const mixed = report.policy?.model === "qualified_unloaded_transfer_resources/1";
  const resources = [report.primary, ...(report.policy?.additional_resources || [])];
  const owners = new Map(resources.filter(Boolean).map(resource => [resource.id, resource.attending_worker]));
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const usage = table(parent, `${label}: ${mixed ? "qualified" : "independent"} transfer resource usage`,
    ["Schedule", "Resource", ...(mixed ? ["Attending worker"] : []), "Handoffs", "Occupied work (s)", "First start (s)", "Last finish (s)"]);
  for (const [name, schedule] of [["Baseline", report.baseline], ["Selected", report.selected]]) {
    for (const row of schedule || []) cells(usage, [name, row.resource,
      ...(mixed ? [owners.get(row.resource) ?? "Independent resource"] : []), metric(row.handoffs),
      metric(seconds(row.occupied_milliseconds)),
      row.handoffs === 0 ? "Unused" : metric(seconds(row.first_start_milliseconds)),
      row.handoffs === 0 ? "Unused" : metric(seconds(row.last_finish_milliseconds))]);
  }
  const edges = table(parent, `${label}: source-qualified transfer resource edges`,
    ["Resource", ...(mixed ? ["Attending worker"] : []), "From cell", "To cell", "Complete handoff work (s)"]);
  for (const resource of resources) {
    for (const edge of resource?.transfers || []) cells(edges, [resource.id,
      ...(mixed ? [resource.attending_worker ?? "Independent resource"] : []), edge.from, edge.to,
      metric(seconds(edge.milliseconds))]);
  }
  const note = document.createElement("p");
  note.textContent = (mixed ?
    "Each handoff uses its selected qualified carrier. Independent resources occupy their complete positioning, pickup, movement, deposit and return interval. " +
    "Worker-owned resources share the named person's clock and location with machine attendance and other owned resources; empty approach uses that worker's travel qualification. " +
    "Different resources can overlap only when their worker, cell, fixture, staging and calendar constraints allow it. " :
    "Each independent transfer resource is occupied for its complete qualified positioning, pickup, movement, deposit and return interval. " +
    "Different resources can overlap while cell, worker, fixture, staging and calendar constraints still apply. ") +
    "The handoff table preserves native dispatch order, including overlapping intervals; no browser rescheduling is applied. " +
    "Unused resources retain their qualifications without adding work. Summed resource work is distinct from elapsed completion. " +
    "Physical independence, factory performance and hardware execution require separate qualification.";
  parent.append(note);
  detail(parent, `${label}: ${mixed ? "transfer pool ownership" : "transfer pool independence"}, resource sources and complete usage`, report);
}
function sewingRoutedStaging(parent, routing, label) {
  const report = routing.bounded_staging;
  if (!report) return;
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const capacity = table(parent, `${label}: finite unloaded-garment staging`,
    ["Cell", "Capacity (garment slots)", "Baseline peak", "Selected peak", "Baseline final", "Selected final"]);
  const capacities = report.cell_capacities || Object.fromEntries(
    Object.keys(report.selected?.peak_reserved_slots || {}).map(cell => [cell, report.capacity]));
  for (const [cell, slots] of Object.entries(capacities)) cells(capacity, [cell,
    metric(slots), metric(report.baseline?.peak_reserved_slots?.[cell]), metric(report.selected?.peak_reserved_slots?.[cell]),
    metric(report.baseline?.final_reserved_slots?.[cell]), metric(report.selected?.final_reserved_slots?.[cell])]);
  const reservations = table(parent, `${label}: selected staging reservations`,
    ["Cell", "Garment copy", "Operation", "Reservation", "Reserved from (s)", "Available again (s)"]);
  for (const row of report.selected?.reservations || []) cells(reservations, [row.cell, metric(row.copy), row.operation,
    ({ after_unloading: "After unloading", before_loading: "Before loading" })[row.kind] || row.kind,
    metric(seconds(row.start_milliseconds)), metric(seconds(row.finish_milliseconds))]);
  const note = document.createElement("p");
  note.textContent = "Each garment enters the modeled route at its first loading and leaves for external storage at its final unloading. " +
    "No inbound or outbound transport time is inferred. " +
    (report.handoff_reservations === "source_until_handoff_finish_destination_from_handoff_start/1" ?
      (routing.transfer_pool ? "Each independent mover" : "The independent mover") +
        " conservatively reserves a source slot until the handoff finishes and a destination slot from the handoff's start. " :
      report.handoff_reservations === "source_until_pickup_destination_from_deposit/1" ?
        "Worker-owned handoffs release the source slot at pickup and reserve a destination slot from deposit. " :
      report.handoff_reservations === "selected_carrier_source_boundaries/1" ?
        "Reservations follow the selected carrier: independent handoffs reserve the source until handoff completion and the destination from handoff start; " +
        "worker-owned handoffs release the source at pickup and reserve the destination from deposit. " : "") +
    ((report.selected?.reservations || []).length ? "" : "No positive-duration staging reservations are reported for the selected schedule. ") +
    "Physical staging access, factory performance, seam quality and hardware execution require separate qualification.";
  parent.append(note);
  detail(parent, `${label}: staging source, policy and complete reservation histories`, report);
}
function sewingRoutedWorkholding(parent, routing, label) {
  const report = routing.workholding;
  if (!report) return;
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const local = table(parent, `${label}: routed cell fixture inventory`,
    ["Cell", "Resource", "Available units", "Baseline peak", "Selected peak"]);
  for (const cell of report.cells || []) for (const resource of cell.resources || []) cells(local, [
    cell.cell, resource.id, metric(resource.capacity),
    metric(report.baseline?.local_peak_occupancy?.[cell.cell]?.[resource.id]),
    metric(report.selected?.local_peak_occupancy?.[cell.cell]?.[resource.id]),
  ]);
  if (report.shared_workholding) {
    const pools = table(parent, `${label}: routed shared fixture pools`,
      ["Pool", "Available units", "Baseline peak", "Selected peak"]);
    for (const pool of report.shared_workholding.resources || []) cells(pools, [pool.id, metric(pool.capacity),
      metric(report.baseline?.shared_peak_occupancy?.[pool.id]), metric(report.selected?.shared_peak_occupancy?.[pool.id])]);
  }
  const retained = (report.selected?.holds || []).some(hold =>
    typeof hold.release_operation === "string" && hold.release_operation !== hold.operation);
  const holds = table(parent, `${label}: selected routed fixture reservations`,
    ["Cell", "Garment copy", retained ? "Acquire operation" : "Operation", ...(retained ? ["Release operation"] : []),
      "Hold", "Cell resource", "Shared pool", "Units", "Acquired (s)", "Released after unloading (s)"]);
  for (const hold of report.selected?.holds || []) cells(holds, [hold.cell, metric(hold.copy), hold.operation,
    ...(retained ? [hold.release_operation ?? hold.operation] : []),
    hold.hold, hold.resource, hold.pool || "Cell local", metric(hold.units),
    metric(seconds(hold.acquired_at_milliseconds)), metric(seconds(hold.released_at_milliseconds))]);
  const note = document.createElement("p");
  note.textContent = "Routed fixtures are reserved before loading and remain occupied through setup, feed and unloading. " +
    "A release can supply an acquisition at the same instant. Shared pools constrain overlapping operations across specialist cells, including reservations already placed later in time. " +
    (retained ? "Retained fixtures stay reserved at their owning cell until the declared release operation finishes unloading, including intervening waits and unloaded garment handoffs; " :
      "These holds end at their operation; ") +
    "occupied fixtures are not transferred with garments. Physical fixture access, pool access and machine execution require separate qualification.";
  parent.append(note);
  detail(parent, `${label}: routed fixture sources, cell locks and complete reservation histories`, report);
}
function sewingRoutedLabor(parent, routing, label) {
  const report = routing.attending_labor;
  if (!report) return;
  const transfer = report.transfer;
  const ownedTransfers = report.owned_transfers ?? (transfer ? [transfer] : []);
  const carries = ownedTransfers.length > 0;
  const mixed = routing.transfer_pool?.policy?.model === "qualified_unloaded_transfer_resources/1";
  const eligible = report.policy?.model === "eligible_full_operation_attendance/1";
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const totals = table(parent, `${label}: routed attending labor`,
    ["Schedule", "Travel (s)", "Waiting (s)", "Full attendance (s)", ...(carries ? ["Garment carry (s)"] : [])]);
  for (const [name, timeline] of [["Baseline", report.baseline], ["Selected", report.selected]]) cells(totals, [name,
    metric(seconds(timeline?.travel_milliseconds)), metric(seconds(timeline?.waiting_milliseconds)),
    metric(seconds(timeline?.attended_milliseconds)), ...(carries ? [metric(seconds(timeline?.transfer_milliseconds))] : [])]);
  const workers = table(parent, `${label}: qualified attending workers`,
    ["Worker", eligible ? "Qualified cells" : "Cells", "Available (s)", "Inclusive finish limit (s)"]);
  for (const worker of report.policy?.workers || []) cells(workers, [worker.id, (worker.cells || []).join(", "),
    metric(seconds(worker.available_at_milliseconds)), typeof worker.available_until_milliseconds === "number" ?
      metric(seconds(worker.available_until_milliseconds)) : "Open ended"]);
  if (eligible || mixed) {
    const usage = table(parent, `${label}: qualified worker usage`,
      ["Schedule", "Worker", "Operations", ...(carries ? ["Garment handoffs"] : []), "Travel (s)", "Waiting (s)", "Full attendance (s)",
        ...(carries ? ["Garment carry (s)"] : []), "First departure (s)", "Last finish (s)"]);
    for (const [name, timeline] of [["Baseline", report.baseline], ["Selected", report.selected]]) {
      for (const row of timeline?.worker_usage || []) cells(usage, [name, row.worker, metric(row.operations),
        ...(carries ? [metric(row.handoffs)] : []),
        metric(seconds(row.travel_milliseconds)), metric(seconds(row.waiting_milliseconds)),
        metric(seconds(row.attended_milliseconds)), ...(carries ? [metric(seconds(row.transfer_milliseconds))] : []),
        row.first_departure_milliseconds === null ? "Unused" : metric(seconds(row.first_departure_milliseconds)),
        row.last_finish_milliseconds === null ? "Unused" : metric(seconds(row.last_finish_milliseconds))]);
    }
  }
  const steps = table(parent, `${label}: selected attending worker timeline`,
    ["Worker", "Garment copy", "Operation", "From", "Cell", "Departure (s)", "Arrival (s)",
      "Loading (s)", "Feed (s)", "Unloading complete (s)"]);
  for (const step of report.selected?.steps || []) cells(steps, [step.worker, metric(step.copy), step.operation,
    step.from_cell ?? "Declared initial location", step.cell, metric(seconds(step.departure_milliseconds)),
    metric(seconds(step.arrival_milliseconds)), metric(seconds(step.loading_start_milliseconds)),
    metric(seconds(step.feed_start_milliseconds)), metric(seconds(step.finish_milliseconds))]);
  if (carries) {
    const transfers = table(parent, `${label}: selected worker-owned garment transfers`,
      ["Worker", "Resource", "Garment copy", "After operation", "Before operation", "Worker from", "Pickup cell", "Deposit cell",
        "Approach starts (s)", "At pickup cell (s)", "Pickup and carry starts (s)", "Deposit complete (s)"]);
    for (const step of report.selected?.transfers || []) cells(transfers, [step.worker, step.resource, metric(step.copy),
      step.from_operation, step.to_operation, step.from_cell ?? "Declared initial location", step.source_cell, step.destination_cell,
      metric(seconds(step.departure_milliseconds)), metric(seconds(step.arrival_milliseconds)),
      metric(seconds(step.start_milliseconds)), metric(seconds(step.finish_milliseconds))]);
  }
  const note = document.createElement("p");
  note.textContent = "Each named worker attends the complete operation, including feed and final unloading. " +
    (eligible ? "Each operation selects a worker qualified for its actual cell. Qualification domains may overlap; " +
      "travel, waiting and every machine phase remain exclusive on the selected person. Unused qualified workers remain visible. " +
      "The first and last clocks span that worker's use; summed work excludes idle gaps. " :
      "Travel and waiting also occupy that worker; cells assigned to the same person cannot use them concurrently. ") +
    (mixed ? "Worker-owned carriers: " + ownedTransfers.map(resource => `${resource.id} — ${resource.attending_worker}`).join("; ") + ". " +
      "Actual owned handoffs appear on the same worker timeline as machine attendance, including empty approach and pickup through deposit. " +
      "Multiple resources owned by one worker cannot overlap that person's other duties. Independent carriers retain their separate clocks. " :
    transfer ? `Worker ${transfer.attending_worker} performs the garment handoffs using resource ${transfer.id}. ` +
      "Empty approach is charged to worker travel; pickup, carrying and deposit occupy the same worker and end at the destination cell. " +
      "The worker's machine attendance and handoffs cannot overlap. " : routing.transfer_pool ?
        "Garment handoffs use the independently qualified transfer pool. " : "Garment handoffs retain their separate qualified resource. ") +
    "These source-qualified modeled times do not establish measured labor performance or hardware authorization.";
  parent.append(note);
  detail(parent, `${label}: attending worker sources, cell locks and complete replay`, report);
}
function sewingRoutedCopyWindows(parent, routing, label) {
  const report = routing.copy_windows;
  if (!report) return;
  const milliseconds = value => Number.isSafeInteger(value) ? String(value) : "Unavailable";
  const delivery = routing.maximum_tardiness;
  if (delivery) {
    const score = table(parent, `${label}: worst garment delivery delay`,
      ["Baseline (ms)", "Selected (ms)", "Lower bound (ms)", "Minimum proved in search scope"]);
    cells(score, [milliseconds(delivery.baseline_milliseconds), milliseconds(delivery.selected_milliseconds),
      milliseconds(delivery.lower_bound_milliseconds), delivery.optimality_proven ? "Yes" : "No"]);
  }
  const timings = table(parent, `${label}: garment arrivals and completion deadlines`,
    ["Schedule", "Garment copy", "First cell", "Available at (ms)", "Loading starts (ms)",
      "Waiting before loading (ms)", "Final unloading (ms)", "Complete by (ms)", "Deadline slack (ms)",
      ...(delivery ? ["Due at (ms)", "Tardiness (ms)"] : [])]);
  for (const [name, rows] of [["Baseline", report.baseline], ["Selected", report.selected]]) {
    for (const row of rows) cells(timings, [name, metric(row.copy), row.first_cell,
      milliseconds(row.available_at_milliseconds), milliseconds(row.loading_start_milliseconds),
      milliseconds(row.waiting_milliseconds), milliseconds(row.finish_milliseconds),
      row.complete_by_milliseconds === undefined ? "None declared" : milliseconds(row.complete_by_milliseconds),
      row.complete_by_milliseconds === undefined ? "No deadline" : milliseconds(row.deadline_slack_milliseconds),
      ...(delivery ? [row.due_at_milliseconds === undefined ? "None declared" : milliseconds(row.due_at_milliseconds),
        row.due_at_milliseconds === undefined ? "No due time" : milliseconds(row.tardiness_milliseconds)] : [])]);
  }
  const note = document.createElement("p");
  note.textContent = "All times are exact integer milliseconds from the common job origin. " +
    "Separately qualified unloaded waiting precedes first loading, outside finite in-process staging. " +
    "Deadlines are authored requirements on complete final unloading, not measured process durations. " +
    "No inbound transport or external holding-area capacity is inferred. " +
    "These schedules do not reserve factory resources or authorize hardware execution.";
  parent.append(note);
  detail(parent, `${label}: copy arrivals, deadlines and waiting qualification`, report);
}
function sewingRouting(parent, plan, label = "Selected sewing plan") {
  const report = plan?.production?.routing;
  if (!report) return;
  const policy = plan.options?.production?.routing;
  const eligible = policy?.model === "eligible_operation_route/1";
  const eligibleLabor = report.attending_labor?.policy?.model === "eligible_full_operation_attendance/1";
  const mixedTransfers = report.transfer_pool?.policy?.model === "qualified_unloaded_transfer_resources/1";
  const transferOwners = new Map(mixedTransfers ?
    [report.transfer_pool.primary, ...(report.transfer_pool.policy.additional_resources || [])]
      .filter(Boolean).map(resource => [resource.id, resource.attending_worker]) : []);
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const totals = table(parent, `${label}: routed completion and aggregate work`,
    ["Schedule", "Completion (s)", "Total feed work (s)", "Scheduled feed work (s)",
      "Total setup work (s)", "Total loading/unloading (s)", "Total transfer work (s)"]);
  for (const [name, timeline] of [[report.baseline_replaced ? "Feasible replacement baseline" : "Copy-order baseline", report.baseline],
      [eligible ? "Selected route and cell dispatch" : "Selected route dispatch", report.selected]]) cells(totals, [name,
    metric(seconds(timeline?.makespan_milliseconds)), metric(timeline?.feed_seconds),
    metric(seconds(timeline?.scheduled_feed_milliseconds)), metric(seconds(timeline?.setup_milliseconds)),
    metric(seconds(timeline?.handling_milliseconds)), metric(seconds(timeline?.transfer_milliseconds))]);
  if (report.feed_time_search) {
    const search = report.feed_time_search;
    const milliseconds = value => Number.isSafeInteger(value) && value >= 0 ? String(value) : "Unavailable";
    const feed = table(parent, label + ": routed feed-work objective and proof",
      ["Selected scheduled feed work (ms)", "Independent feed lower bound (ms)", "Lower bound attained",
        "Feed minimum proved", "Inclusive completion deadline (ms)"]);
    cells(feed, [milliseconds(search.selected_feed_milliseconds), milliseconds(search.lower_bound_feed_milliseconds),
      String(search.lower_bound_attained), String(search.optimality_proven),
      search.completion_deadline_milliseconds == null ? "None declared" : milliseconds(search.completion_deadline_milliseconds)]);
    const scope = document.createElement("p");
    scope.textContent = "Scheduled feed work sums the integer millisecond feed durations of actual assigned operations. " +
      "Raw feed seconds and elapsed completion remain separate quantities. A declared completion deadline restricts admissible " +
      "complete schedules; feed and minimum completion-time proofs are independent.";
    parent.append(scope);
  }
  if (report.thread_order_search) {
    const search = report.thread_order_search;
    const cost = table(parent, `${label}: routed thread-order cost and proof`,
      ["Currency", "Selected order cost", "Completion deadline (s)", "Order evaluations",
        "Unresolved assignments", "Order budget exhausted", "Cost minimum proved"]);
    cells(cost, [search.currency || "Unavailable",
      typeof search.selected_order_cost === "number" ? metric(search.selected_order_cost) : "Unavailable",
      typeof search.completion_deadline_milliseconds === "number" ? metric(seconds(search.completion_deadline_milliseconds)) : "None declared",
      metric(search.order_evaluations), metric(search.unresolved_assignments),
      search.order_budget_exhausted ? "Yes" : "No", search.optimality_proven ? "Yes" : "No"]);
    const scope = document.createElement("p");
    scope.textContent = (search.optimality_proven ?
      "Minimum selected thread order cost proved within the declared eligible-cell assignments and order search. " :
      "The minimum selected thread order cost is not proved. ") +
      "This proof concerns the qualified discrete thread purchase, including assigned stitch demand and declared setup waste. " +
      "A completion deadline constrains feasible assignments when declared. Cost proof and minimum completion-time proof are independent. " +
      (search.order_budget_exhausted ? "The order search reached its declared evaluation limit. " : "") +
      (search.unresolved_assignments ? "Unresolved assignments prevent a global cost proof." : "");
    parent.append(scope);
  }
  const route = table(parent, `${label}: ${eligible ? "eligible cells by garment operation" : "fixed garment route"}`,
    ["Step", "Operation", "Physical cell", ...(eligible ? ["Authored seed", "Selected copies"] : []),
      "Qualified machine", "Needle", "Thread", "Maximum stitch (mm)", "Stitches/min"]);
  for (const [index, step] of (report.route || []).entries()) {
    for (const cell of eligible ? step.eligible_cells || [] : [step.cell]) {
      const source = report.cell_plans?.find(item => item.cell === cell);
      const pass = source?.plan?.seams?.find(item => (item.pass.id || item.pass.seam) === step.operation)?.pass;
      const copies = (report.selected?.operations || []).filter(item => item.operation_id === step.operation && item.cell === cell).length;
      cells(route, [metric(index + 1), step.operation, cell,
        ...(eligible ? [cell === step.cell ? "Yes" : "No", metric(copies)] : []),
        source?.plan?.options?.machine?.id || "Unavailable", pass?.needle || "Unavailable", pass?.thread || "Unavailable",
        metric(pass?.max_stitch_mm), metric(pass?.stitches_per_minute)]);
    }
  }
  const operations = table(parent, `${label}: selected routed operation timeline`,
    ["Global garment copy", "Operation", "Cell", ...(eligibleLabor ? ["Attending worker"] : []), "Loading starts (s)", "Setup starts (s)",
      "Feed starts (s)", "Feed finishes (s)", "Unloaded and cell free (s)"]);
  for (const step of report.selected?.operations || []) cells(operations, [metric(step.copy), step.operation_id, step.cell,
    ...(eligibleLabor ? [step.attending_worker ?? "Unavailable"] : []),
    metric(seconds(step.loading_start_milliseconds)), metric(seconds(step.setup_start_milliseconds)),
    metric(seconds(step.feed_start_milliseconds)), metric(seconds(step.feed_finish_milliseconds)),
    metric(seconds(step.finish_milliseconds))]);
  const transfers = table(parent, `${label}: selected garment transfers`,
    [...(report.transfer_pool ? ["Resource"] : []), ...(mixedTransfers ? ["Attending worker"] : []),
      "Global garment copy", "After operation", "Before operation", "From cell", "To cell", "Starts (s)", "Arrives (s)"]);
  for (const step of report.selected?.transfers || []) cells(transfers, [...(report.transfer_pool ? [step.resource || "Unavailable"] : []),
    ...(mixedTransfers ? [transferOwners.get(step.resource) ?? "Independent resource"] : []),
    metric(step.copy), step.from_operation,
    step.to_operation, step.from, step.to, metric(seconds(step.start_milliseconds)), metric(seconds(step.finish_milliseconds))]);
  const resources = table(parent, `${label}: qualified routing availability`,
    ["Resource", "Available (s)", "Inclusive finish limit (s)"]);
  for (const cell of policy?.cells || []) cells(resources, [cell.id, metric(seconds(cell.available_at_milliseconds)),
    typeof cell.available_until_milliseconds === "number" ? metric(seconds(cell.available_until_milliseconds)) : "Open ended"]);
  for (const resource of report.transfer_pool ?
      [report.transfer_pool.primary, ...(report.transfer_pool.policy?.additional_resources || [])] : [policy?.transfer]) {
    if (resource) cells(resources, [resource.id, metric(seconds(resource.available_at_milliseconds)),
      typeof resource.available_until_milliseconds === "number" ? metric(seconds(resource.available_until_milliseconds)) : "Open ended"]);
  }
  if (report.availability_calendars) {
    const calendars = report.availability_calendars;
    const windows = table(parent, `${label}: nonpreemptive operating windows`,
      ["Resource", "Window", "Opens (s)", "Inclusive finish (s)"]);
    for (const [resource, intervals] of Object.entries(calendars.resources)) {
      for (const [index, interval] of intervals.entries()) cells(windows, [resource, metric(index + 1),
        metric(seconds(interval.start_milliseconds)), metric(seconds(interval.end_milliseconds))]);
    }
    const scope = document.createElement("p");
    scope.textContent = "Each listed window contains a complete occupied interval. Machine loading, setup, feed and unloading stay together; " +
      "worker windows include empty travel, waiting and full attendance or carrying. Fixture delays recheck the windows. " +
      "Gaps preserve machine setup and worker location. Resources without a listed calendar retain their outer availability. " +
      "These qualified planning inputs do not reserve live resources or authorize hardware.";
    parent.append(scope);
    detail(parent, `${label}: operating calendar source and exact windows`, calendars);
  }
  sewingRoutedCopyWindows(parent, report, label);
  sewingRoutedTransferPool(parent, report, label);
  sewingRoutedStaging(parent, report, label);
  sewingRoutedWorkholding(parent, report, label);
  sewingRoutedLabor(parent, report, label);
  for (const source of report.cell_plans || []) {
    sewingAccess(parent, source.plan, `${label}: routed cell ${source.cell}`);
    detail(parent, `${label}: routed cell ${source.cell} admitted operations and exact geometry`, source);
  }
  const note = document.createElement("p");
  note.textContent = (report.optimality_proven ?
    (eligible ? "Minimum completion time proved by the declared eligible-cell model's independent lower bound. " :
      "Minimum completion time proved within the declared fixed-route dispatch search. ") :
    "Complete feasible routed schedule retained; minimum completion time is not proved. ") +
    `Lower bound: ${metric(seconds(report.lower_bound_makespan_milliseconds))} s; search work: ${metric(report.search_nodes)}. ` +
    (report.budget_exhausted ? "The dispatch search reached its work limit. " : "") +
    (report.baseline_replaced ? "The copy-order seed could not satisfy the qualified routing constraints; a complete feasible replacement is shown. " : "") +
    (eligible ?
      "Each garment follows the same explicit operation sequence and can choose a different qualified cell at each step. " +
      "Every eligible operation/cell pair is qualified; selected copy counts distinguish used recipes from unused alternatives. " +
      "The outer one-garment seam table is the authored seed reference; the selected timeline, stitch stream and batch totals use actual cell assignments. " :
      "Each garment follows the same explicit operation route. Each specialist cell qualifies only its assigned operations. ") +
    (eligibleLabor ? "Qualified worker selection, individual travel and availability constrain each complete loading, setup, feed and unloading interval. " :
      report.attending_labor ? "Explicit worker ownership and availability constrain the complete loading, setup, feed and unloading interval. " :
      "Each dedicated worker attends loading, setup, feed and unloading before the cell becomes free. ") +
    (mixedTransfers ? "The qualified transfer pool selects independent or worker-owned carriers for each handoff, preserving shared worker duties and resource availability. " :
    policy?.transfer?.attending_worker ?
      `Worker ${policy.transfer.attending_worker} and the qualified transfer resource are both reserved from pickup through deposit; ` +
      "empty approach uses the worker's travel qualification. " :
      report.transfer_pool ? "The declared independent transfer pool permits concurrent unloaded garment handoffs on different qualified resources. " :
        "One separately qualified transfer resource serializes unloaded garment handoffs; its source duration includes positioning, pickup, movement and deposit. ") +
    (report.bounded_staging?.cell_capacities ? "Finite unloaded staging is enforced at the per-cell capacities shown in the staging table. " :
      report.bounded_staging ? `Finite unloaded staging is enforced at ${metric(report.bounded_staging.capacity)} garment slots per cell. ` :
      `Qualified staging has ${metric(policy?.staging_capacity)} garment slots. `) +
    "Stitch geometry and thread demand come from the actual assigned cell. Elapsed completion is distinct from summed machine and transfer work. " +
    "The proof covers the supplied route and dispatch model; it does not establish unrestricted factory optimality, measured seam quality or hardware authorization.";
  parent.append(note);
  detail(parent, `${label}: route sources, cell locks and complete baseline/selected timelines`, { policy, report });
}
function sewingParallel(parent, plan, label = "Selected sewing plan") {
  const report = plan?.production?.parallel;
  if (!report) return;
  const heterogeneous = Boolean(report.cell_plans?.length);
  const windowed = Boolean(report.availability);
  const operator = report.shared_operator;
  const operatorPool = Boolean(operator?.operators?.length);
  const operatorNames = operatorPool ? operator.operators : operator ? [operator.operator] : [];
  const jointOrderSearch = operator?.serial_order_scope === "bounded_joint_operation_order_search/1";
  const orderSearch = report.thread_order_search;
  const feedSearch = report.feed_time_search;
  const calendars = operator?.availability_calendars;
  const cellCalendars = report.availability_calendars;
  const calendarOrderSearch = report.calendar_order_scope === "bounded_calendar_order_search/1";
  const pools = report.shared_workholding;
  const seconds = value => typeof value === "number" ? value / 1000 : null;
  const totals = table(parent, `${label}: parallel completion and aggregate work`,
    ["Allocation", "Completion (s)", "Total feed work (s)", "Scheduled feed work (s)", "Total setup work (s)", "Total handling work (s)"]);
  const baselineLabel = report.availability?.baseline_replaced || operator?.baseline_replaced || orderSearch?.baseline_replaced || feedSearch?.baseline_replaced ?
    "Feasible replacement baseline" : "Single-cell baseline";
  for (const [name, allocation] of [[baselineLabel, report.baseline], ["Selected cells", report.selected]]) {
    cells(totals, [name, metric(seconds(allocation?.makespan_milliseconds)), metric(allocation?.feed_seconds),
      metric(seconds(allocation?.scheduled_feed_milliseconds)), metric(seconds(allocation?.setup_milliseconds)),
      metric(seconds(allocation?.handling_milliseconds))]);
  }
  if (feedSearch) {
    const milliseconds = value => Number.isSafeInteger(value) && value >= 0 ? String(value) : "Unavailable";
    const proof = value => typeof value === "boolean" ? String(value) : "Unknown";
    const feed = table(parent, `${label}: parallel feed-work objective and proof`,
      ["Selected scheduled feed work (ms)", "Independent feed lower bound (ms)", "Lower bound attained",
        "Feed minimum proved", "Inclusive completion deadline (ms)", "Unresolved cell counts"]);
    cells(feed, [milliseconds(feedSearch.selected_feed_milliseconds), milliseconds(feedSearch.lower_bound_feed_milliseconds),
      proof(feedSearch.lower_bound_attained), proof(feedSearch.optimality_proven),
      feedSearch.completion_deadline_milliseconds == null ? "None declared" : milliseconds(feedSearch.completion_deadline_milliseconds),
      metric(feedSearch.unresolved_cell_counts)]);
    const scope = document.createElement("p");
    scope.textContent = (operator || cellCalendars ?
      "Feed work is rounded upward separately for each positive operation under the qualified operation-timing model. " :
      "Feed work is rounded upward once per used cell under the declared whole-garment allocation model. ") +
      "The feed minimum is separate from the minimum completion time: a selected allocation can finish later while using less feed work. " +
      "Any declared deadline includes complete cell setup, handling, feed and final unloading. " +
      (operator ? "The selected timeline enforces shared labor, calendars and fixture pools. The feed lower bound relaxes those resources; " +
        (jointOrderSearch ? "joint operation-order search completion alone is separate from the independent feed-minimum proof. " :
          "exhausting the retained-order dispatch search alone cannot prove a global feed minimum. ") : "") +
      "Unresolved inner schedules cannot supply an unverified feasible allocation; attaining the independent lower bound proves the feed minimum.";
    parent.append(scope);
  }
  if (orderSearch) {
    const orders = table(parent, `${label}: complete thread-order allocation`,
      ["Currency", "Selected order cost", "Inclusive deadline (ms)", "Count search complete", "Cost minimum proved",
        "Count search nodes", "Complete order evaluations", "Unresolved orders", "Unresolved cell counts",
        "Count work limit reached", "Order work limit reached",
        ...(operator && !jointOrderSearch ? ["Retained-order cost minimum proved"] : [])]);
    cells(orders, [orderSearch.currency, metric(orderSearch.selected_order_cost),
      orderSearch.completion_deadline_milliseconds == null ? "None" : metric(orderSearch.completion_deadline_milliseconds),
      String(orderSearch.search_complete), String(orderSearch.optimality_proven), metric(orderSearch.search_nodes),
      metric(orderSearch.order_evaluations), metric(orderSearch.unresolved_assignments), metric(orderSearch.unresolved_cell_counts),
      String(orderSearch.assignment_budget_exhausted), String(orderSearch.order_budget_exhausted),
      ...(operator && !jointOrderSearch ? [typeof orderSearch.retained_order_optimality_proven === "boolean"
        ? String(orderSearch.retained_order_optimality_proven) : "Unknown"] : [])]);
  }
  const machines = table(parent, `${label}: selected physical cells`,
    ["Cell", ...(heterogeneous ? ["Qualified machine"] : []), "Global garment copies (zero-based)", "Available (s)",
      ...(windowed ? ["Finish limit (s)"] : []), "Complete (s)", "Raw feed (s)", "Feed rounding (ms)", "Cell order minimum proved"]);
  const operations = table(parent, `${label}: cell-local sewing order`,
    ["Cell", "Position in cell", "Global garment copy", "Operation", "Needle", "Thread",
      ...(heterogeneous ? ["Maximum stitch (mm)", "Stitches/min"] : []), "Required local predecessors"]);
  for (const cell of report.selected?.cells || []) {
    const schedule = cell.schedule;
    const source = report.cell_plans?.find(item => item.cell === cell.cell);
    const sourcePlan = source?.plan || plan;
    cells(machines, [cell.cell, ...(heterogeneous ? [sourcePlan.options?.machine?.id || "Unavailable"] : []),
      cell.copies.join(", ") || "Idle", metric(seconds(cell.available_at_milliseconds)),
      ...(windowed ? [typeof cell.available_until_milliseconds === "number" ? metric(seconds(cell.available_until_milliseconds)) : "Open ended"] : []),
      schedule ? metric(seconds(cell.finish_milliseconds)) : "Idle", metric(schedule?.feed_seconds),
      metric(typeof cell.feed_padding_seconds === "number" ? cell.feed_padding_seconds * 1000 : null),
      schedule ? String(schedule.ordering.optimality_proven) : "No work"]);
    if (!schedule) continue;
    for (const [i, id] of schedule.ordering.selected_order.entries()) {
      const operation = schedule.operations.find(item => item.id === id);
      const pass = sourcePlan.seams[operation.seam_index].pass;
      cells(operations, [cell.cell, metric(i + 1), metric(cell.copies[operation.copy]),
        operation.operation_id, pass.needle, pass.thread,
        ...(heterogeneous ? [metric(pass.max_stitch_mm), metric(pass.stitches_per_minute)] : []),
        operation.after.join(", ") || "None"]);
    }
    const policy = plan.options?.production?.parallel?.cells?.find(item => item.id === cell.cell);
    const local = { production: schedule, options: { production: policy } };
    sewingWorkholding(parent, local, `${label}: cell ${cell.cell} (local copy IDs)`);
    sewingHandling(parent, local, `${label}: cell ${cell.cell} (local copy IDs)`);
    if (heterogeneous) {
      sewingAccess(parent, sourcePlan, `${label}: cell ${cell.cell}`);
      detail(parent, `${label}: cell ${cell.cell} qualified machine, recipes and exact station geometry`, source);
    }
  }
  if (windowed) {
    const windows = table(parent, `${label}: ${operator ? "cell-only window relaxation" : "qualified cell availability"}`,
      ["Cell", "Garment count", "Finish limit (s)", "Complete incumbent finish (s)", "Finish lower bound (s)", "Window admission"]);
    for (const cell of report.availability.cells || []) {
      for (const count of cell.counts || []) cells(windows, [cell.cell, metric(count.copies),
        typeof cell.available_until_milliseconds === "number" ? metric(seconds(cell.available_until_milliseconds)) : "Open ended",
        metric(seconds(count.incumbent_finish_milliseconds)), metric(seconds(count.lower_bound_finish_milliseconds)),
        count.feasible ? (calendarOrderSearch ? "Complete calendar-searched order fits every opening" : cellCalendars ? "Complete retained order fits every opening" : calendars ? "Fits before calendar and shared-resource constraints" : pools ? "Fits without shared-resource contention" : operator ? "Fits without operator contention" : "Fits") : count.infeasibility_proven ? "Cannot fit: proved" : "Unresolved search"]);
    }
  }
  if (cellCalendars) {
    const openings = table(parent, `${label}: qualified independent cell calendars`,
      ["Cell", "Window", "Starts (s)", "Ends (s)"]);
    for (const [cell, windows] of Object.entries(cellCalendars.resources || {})) {
      for (const [index, window] of windows.entries()) cells(openings, [cell, metric(index + 1),
        metric(seconds(window.start_milliseconds)), metric(seconds(window.end_milliseconds))]);
    }
    const delays = table(parent, `${label}: independent cell calendar delays`,
      ["Cell", "Unoccupied calendar delay (s)"]);
    const calendarTimed = (report.selected?.cells || []).some(cell => cell.schedule?.ordering?.calendar_timing);
    const calendarSearch = calendarTimed ? table(parent, `${label}: independent cell calendar order search`,
      ["Cell", "Serial incumbent finish (s)", "Selected calendar finish (s)", "Calendar finish lower bound (s)",
        "Calendar search nodes", "Calendar search complete", "Calendar finish minimum proved",
        "Calendar infeasibility proved", "Calendar work limit reached", "Productive work minimum proved"]) : null;
    const timeline = table(parent, `${label}: selected independent cell timeline`,
      ["Cell", "Local operation", "Global copy", "Handling starts (s)", "Setup starts (s)",
        "Feed starts (s)", "Complete (s)"]);
    for (const cell of report.selected?.cells || []) {
      cells(delays, [cell.cell, cell.calendar_timeline
        ? metric(seconds(cell.calendar_timeline.calendar_delay_milliseconds)) : "Idle"]);
      if (calendarSearch) {
        const ct = cell.schedule?.ordering?.calendar_timing;
        if (!cell.schedule) {
          cells(calendarSearch, [cell.cell, "Idle", "Idle", "Idle", "Idle", "Idle", "No work", "No work", "Idle", "No work"]);
        } else if (!ct) {
          cells(calendarSearch, [cell.cell, "Not recorded", "Not recorded", "Not recorded", "Not recorded",
            "Not recorded", "Not recorded", "Not recorded", "Not recorded", String(cell.schedule.ordering.optimality_proven)]);
        } else {
          cells(calendarSearch, [cell.cell,
            ct.serial_incumbent_finish_milliseconds == null ? "Does not fit" : metric(seconds(ct.serial_incumbent_finish_milliseconds)),
            ct.selected_finish_milliseconds == null ? "None" : metric(seconds(ct.selected_finish_milliseconds)),
            metric(seconds(ct.lower_bound_finish_milliseconds)), metric(ct.search_nodes),
            String(ct.search_complete), String(ct.optimality_proven), String(ct.infeasibility_proven),
            String(ct.budget_exhausted), String(cell.schedule.ordering.optimality_proven)]);
        }
      }
      for (const step of cell.calendar_timeline?.steps || []) cells(timeline, [cell.cell,
        step.operation ?? "Final unloading", typeof step.copy === "number" ? metric(step.copy) : "Batch end",
        metric(seconds(step.handling_start_milliseconds)), metric(seconds(step.setup_start_milliseconds)),
        metric(seconds(step.feed_start_milliseconds)), metric(seconds(step.finish_milliseconds))]);
    }
    detail(parent, `${label}: independent cell calendar qualification and exact windows`, cellCalendars);
  }
  if (operator) {
    const labor = table(parent, `${label}: shared operator work`,
      ["Operator", "Busy (s)", "Travel (s)", "Waiting (s)", ...(calendars ? ["Unoccupied calendar delay (s)"] : []),
        ...(jointOrderSearch ? ["Joint order search nodes"] : []),
        jointOrderSearch ? "Joint order search complete" : "Restricted search complete", "Operator work limit reached"]);
    cells(labor, [operatorPool ? operatorNames.join(", ") : operator.operator, metric(seconds(operator.selected?.busy_milliseconds)),
      metric(seconds(operator.selected?.transfer_milliseconds)), metric(seconds(operator.selected?.waiting_milliseconds)),
      ...(calendars ? [metric(seconds(operator.selected?.calendar_delay_milliseconds))] : []),
      ...(jointOrderSearch ? [metric(operator.search_nodes)] : []),
      String(operator.search_complete), String(operator.budget_exhausted)]);
    if (operatorPool) {
      const policy = plan.options?.production?.parallel?.shared_operator;
      const workers = table(parent, `${label}: qualified operator pool`,
        ["Operator", "Eligible cells", "Available (s)", "Inclusive finish limit (s)",
          "Busy (s)", "Travel (s)", "Waiting (s)", ...(calendars ? ["Unoccupied calendar delay (s)"] : []),
          "Last attended release (s)"]);
      for (const name of operatorNames) {
        const person = name === policy?.operator ? policy : policy?.additional_operators?.find(item => item.operator === name);
        const usage = operator.selected?.operator_usage?.find(item => item.operator === name);
        const eligibility = person?.eligible_cells || (name === policy?.operator ? Object.keys(policy?.cells || {}) : null);
        const skills = eligibility?.map(cell => {
          if (!person?.attendance_by_cell) return cell;
          const row = person.attendance_by_cell[cell];
          const phases = [...(row?.operations || []), ...(row?.final_unload ? ["final unload"] : [])];
          return `${cell} (${phases.join(", ")})`;
        });
        cells(workers, [name, skills?.join(", ") || "Unavailable", metric(seconds(person?.available_at_milliseconds)),
          typeof person?.available_until_milliseconds === "number" ? metric(seconds(person.available_until_milliseconds)) : "Open ended",
          metric(seconds(usage?.busy_milliseconds)), metric(seconds(usage?.transfer_milliseconds)),
          metric(seconds(usage?.waiting_milliseconds)), ...(calendars ? [metric(seconds(usage?.calendar_delay_milliseconds))] : []),
          usage?.finish_milliseconds === null ? "Unused" : metric(seconds(usage?.finish_milliseconds))]);
      }
    }
    if (calendars) {
      const openings = table(parent, `${label}: qualified operator and cell calendars`,
        ["Resource", "Window", "Starts (s)", "Ends (s)", "Complete occupied interval"]);
      for (const [resource, windows] of Object.entries(calendars.resources || {})) {
        for (const [index, window] of windows.entries()) cells(openings, [resource, metric(index + 1),
          metric(seconds(window.start_milliseconds)), metric(seconds(window.end_milliseconds)),
          operatorNames.includes(resource) ? "Travel, destination waiting and attendance" : "Handling, setup and autonomous feed"]);
      }
      detail(parent, `${label}: resource calendar qualification and exact windows`, calendars);
    }
    const timeline = table(parent, `${label}: selected shared operator timeline`,
      [...(operatorPool ? ["Operator"] : []), "Cell", "Local operation", "Global copy", "Departure (s)", "Arrival (s)", "Handling starts (s)",
        "Setup starts (s)", "Operator free (s)", "Feed complete (s)"]);
    for (const step of operator.selected?.steps || []) cells(timeline,
      [...(operatorPool ? [step.operator ?? "Unavailable"] : []), step.cell, step.operation ?? "Final unloading", typeof step.copy === "number" ? metric(step.copy) : "Batch end",
        metric(seconds(step.departure_milliseconds)), metric(seconds(step.arrival_milliseconds)),
        metric(seconds(step.handling_start_milliseconds)), metric(seconds(step.setup_start_milliseconds)),
        metric(seconds(step.operator_release_milliseconds)), metric(seconds(step.feed_finish_milliseconds))]);
  }
  sewingSharedWorkholding(parent, plan, label);
  const note = document.createElement("p");
  note.textContent = (report.optimality_proven ?
    "Minimum parallel completion time proved under the declared millisecond planning model. " :
    "Complete feasible cell allocation retained; the minimum parallel completion time is not proved. ") +
    `Lower bound: ${metric(seconds(report.lower_bound_makespan_milliseconds))} s; search work: ${metric(report.search_nodes)}. ` +
    (report.budget_exhausted ? (operator ? "At least one serial or operator search reached its work limit. " : "At least one inner schedule reached its work limit. ") : "") +
    (windowed ? "Every used cell finishes inside its inclusive qualified availability window, including final unloading. " +
      "A lower bound that still fits leaves an over-limit incumbent unresolved. " : "") +
    (report.availability?.baseline_replaced || operator?.baseline_replaced ?
      `The first-cell baseline failed a qualified cell or operator window${pools ? ", shared fixture constraint" : ""}${orderSearch?.completion_deadline_milliseconds != null || feedSearch?.completion_deadline_milliseconds != null ? " or inclusive completion deadline" : ""}; the displayed replacement is the complete selected feasible assignment. ` : "") +
    ((orderSearch?.baseline_replaced || feedSearch?.baseline_replaced) && !report.availability?.baseline_replaced && !operator?.baseline_replaced ?
      "The first-cell baseline missed the inclusive completion deadline; the displayed replacement is the complete selected feasible assignment. " : "") +
    "Every garment stays in one physical cell. " +
    (operator ? (operatorPool ?
      `${operatorNames.length} qualified operators share the cells under their individual eligibility, travel and availability. ` +
      "Each person's travel, waiting, handling, setup and final unloading remain exclusive; different workers and autonomous machine feed may overlap. " +
      "The aggregate labor totals sum person-time; they are not elapsed completion time. Unused workers add no completion time. " :
      "One qualified operator performs exclusive travel, handling, setup and final unloading while explicitly qualified autonomous machine feed may overlap. ") +
      (calendars ? "Each worker trip, destination wait and attended phase fits one qualified opening; each machine phase, including its full feed, fits one cell opening. " +
        "Autonomous feed may continue through an operator break. Calendar delay before departure is unoccupied and separate from destination waiting. " +
        "Existing garment and fixture holds remain active through breaks. " : "") +
      (jointOrderSearch ?
        "The operator search chooses dependency-ready local operations and cell dispatches together, preserving finite fixture lifecycles. " +
        (operatorPool ? "Every attended operation and final unloading also selects an eligible worker; the timeline retains that exact choice. " : "") +
        "The selected cell orders and complete attended timeline are the actual searched schedule, including final unloading. " +
        "A work limit retains a complete feasible incumbent; an unfinished search does not prove that other operation orders are infeasible. " +
        "Minimum completion time remains proved only by attaining the independent global lower bound. " :
        "The operator search considers the retained serial operation orders; completing that search alone does not prove an unrestricted joint optimum. ") +
      (pools ? "Cell-only window receipts ignore shared operator and fixture contention; the selected timeline enforces cell, operator and pool limits. " :
        "Cell-only window receipts ignore operator contention; the selected timeline enforces both cell and operator limits. ") +
      "Each positive feed operation keeps its own upward-rounded time slot, including after attended work or waiting. " :
      "Concurrent operation requires independently qualified machines, fixtures and handling labor. " +
      (cellCalendars ? "Feed is rounded upward separately for each positive operation. " : "Feed is rounded upward once per used cell. ")) +
    (cellCalendars ? "Each complete handling, setup and feed block fits one opening; final unloading also fits one opening. " +
      "Garment, fixture and setup state persist across breaks. Calendar delays are separate from productive work. " +
      (calendarOrderSearch ?
        "Each cell/count uses the remaining shared prefix budget to search dependency- and fixture-feasible operation orders against real openings. " +
        "Calendar completion proof is separate from productive setup/handling optimality; an earlier calendar finish can use more productive work. " +
        "A missing order stays unresolved unless exhausted calendar search or an independent lower bound proves exclusion. " :
        "The allocation replays retained serial operation orders; a failed retained order remains unresolved unless its independent lower bound proves exclusion. " +
        "Completing that retained-order search alone does not prove a global optimum. ") : "") +
    "Each used cell includes its own availability, initial setup and final unloading; raw feed and padding remain separate. " +
    "Elapsed completion is distinct from summed machine work. The retained single-machine reference is not the selected concurrent order. " +
    (heterogeneous ? "Stitch pitch, feed, qualifications and thread consumption come from each selected cell's own admitted plan. " +
      (orderSearch ? "Complete source-qualified thread orders select the allocation within the explicit deadline. Cost proof is separate from makespan proof; missing orders and unresolved cell/count timing withhold a cost minimum. " +
        "Every supplier minimum, increment and tier applies to the combined order. " +
        (operator ? "Cost candidates must complete the actual shared-operator timeline, including final unloading, calendars and fixture holds. " +
          (jointOrderSearch ?
            "A cost minimum requires complete joint count, operation-order and dispatch exploration with every relevant order fully priced and proved. " :
            "The retained-order cost proof covers the selected serial operation orders and their dispatch interleavings; other serial orders remain outside that proof. ") : "") :
        feedSearch ? "The allocation minimizes total scheduled feed work within any declared completion deadline. Thread purchasing cost is a reported consequence, and feed and makespan proofs remain separate. " :
        "The allocation minimizes elapsed completion; its thread purchasing cost and total feed are reported consequences, not separately optimized quantities. ") : "") +
    (operator ? "This calculation does not qualify garment transfers, unmodeled shared resources or hardware execution." :
      "This calculation does not qualify garment transfers, shared operators or hardware execution.");
  parent.append(note);
  detail(parent, `${label}: cell independence, timing sources and complete allocations`, {
    policy: plan.options?.production?.parallel, report });
}
function sewingAccess(parent, plan, label = "Selected sewing plan") {
  if (plan?.production?.parallel?.cell_plans?.length || plan?.production?.routing) return;
  const seams = plan?.seams?.filter(row => row.access || row.pass?.access) || [];
  if (!seams.length) return;
  const clearances = table(parent, `${label}: planar tool and fixture clearance`,
    ["Operation", "Result", "Tool radius (mm)", "Required gap (mm)", "Minimum gap (mm)", "Fixtures", "Complete path segments"]);
  const witnesses = table(parent, `${label}: limiting planar clearance witnesses`,
    ["Operation", "Fixture", "Needle segment", "Fixture edge", "Needle point (mm)", "Fixture point (mm)"]);
  const point = value => Array.isArray(value) ? `[${value.map(metric).join(", ")}]` : "Unknown";
  for (const seam of seams) {
    const report = seam.access, operation = seam.pass.id || seam.pass.seam;
    cells(clearances, [operation, report ? "Declared planar model checked" : "No retained clearance result",
      metric(report?.tool_radius_mm), metric(report?.required_clearance_mm), metric(report?.minimum_clearance_mm),
      metric(report?.fixture_count), metric(report?.checked_segments)]);
    if (report?.witness) {
      const w = report.witness;
      cells(witnesses, [operation, w.fixture, point(w.needle_segment), point(w.fixture_edge),
        point(w.needle_mm), point(w.fixture_mm)]);
    }
    detail(parent, `${label}: ${operation} tool geometry, assembly and qualification sources`, {
      policy: seam.pass.access, assembly: seam.assembly, report });
  }
  const note = document.createElement("p");
  note.textContent = "Clearance uses the declared circular tool envelope over every complete needle-path segment in the operation-local assembly frame. " +
    "Reverse and backtack runs revisit the same swept geometry. The source policy is tied to the exact machine and admitted material/process qualification. " +
    "These retained planar calculations do not establish fixture grip, three-dimensional approach clearance, machine registration or hardware authorization. " +
    "Operations without a retained result remain unchecked.";
  parent.append(note);
}
// Choices reference retained producer plans; preview geometry is always rendered by Rust.
function sewingPreviewCells(plan) {
  const routing = plan.production?.routing, parallel = plan.production?.parallel;
  if (routing) return (routing.cell_plans || []).map(source => {
    const visits = (routing.selected?.operations || []).filter(row => row.cell === source.cell);
    return { cell: source.cell, plan: source.plan, routing, visits, copies: [...new Set(visits.map(row => row.copy))],
      singleTransfer: routing.transfer_pool ? null : plan.options?.production?.routing?.transfer?.id };
  });
  if (parallel) {
    const configured = !!parallel.cell_plans?.length;
    return (parallel.selected?.cells || []).map(cell => ({ cell: cell.cell, copies: cell.copies,
      plan: configured ? parallel.cell_plans.find(source => source.cell === cell.cell)?.plan : plan }));
  }
  return [{ cell: null, plan }];
}
function currentSewingPreviewCell() {
  if (!sewingPreviewSource) return null;
  return sewingPreviewSource.cells.find(cell => cell.cell ===
    (sewingPreviewSource.requiresCell ? $("sewPreviewCell").value : null)) || null;
}
function currentSewingPreviewOperation() {
  return currentSewingPreviewCell()?.plan?.seams?.find(row =>
    (row.pass.id ?? row.pass.seam) === $("sewPreviewOperation").value) || null;
}
function sewingVisitTimes(parent, {routing, singleTransfer}, visits) {
  if (!visits?.length) return;
  const times = table(parent, "Selected route · milliseconds from schedule start", ["Copy", "Station and handoffs"]);
  times.className = "visit-times";
  const labor = routing.attending_labor?.selected;
  const span = (start, end) => `${metric(start)}–${metric(end)}`;
  for (const visit of visits) {
    const {cell, copy, operation_id: op} = visit;
    // Transfers use local operation names. Worker steps and jig holds use copy-qualified IDs.
    const moves = (routing.selected.transfers || []).filter(move => move.copy === copy);
    const handoff = move => {
      const carry = labor?.transfers?.find(row => row.copy === copy && row.from_operation === `${copy}/${move.from_operation}` &&
        row.to_operation === `${copy}/${move.to_operation}` && row.source_cell === move.from && row.destination_cell === move.to);
      const via = [move.resource ?? carry?.resource ?? singleTransfer, carry?.worker].filter(Boolean);
      return span(move.start_milliseconds,move.finish_milliseconds) + (via.length ? " via " + via.join(" · ") : "");
    };
    const lines = [];
    for (const move of moves) if (move.to === cell && move.to_operation === op)
      lines.push(`From ${move.from} after ${move.from_operation} · ${handoff(move)}`);
    const worker = visit.attending_worker ?? labor?.steps?.find(row =>
      row.operation === visit.id && row.cell === cell && row.copy === copy)?.worker;
    if (worker) lines.push("Attending worker · " + worker);
    lines.push(`Load ${metric(visit.loading_start_milliseconds)} · Setup ${metric(visit.setup_start_milliseconds)}`,
      `Feed ${span(visit.feed_start_milliseconds,visit.feed_finish_milliseconds)} · Unloaded ${metric(visit.finish_milliseconds)}`);
    for (const move of moves) if (move.from === cell && move.from_operation === op)
      lines.push(`To ${move.to} for ${move.to_operation} · ${handoff(move)}`);
    for (const hold of routing.workholding?.selected?.holds || []) {
      if (hold.cell !== cell || hold.copy !== copy || (hold.operation !== visit.id && hold.release_operation !== visit.id)) continue;
      const release = hold.release_operation ?? hold.operation;
      const action = release === hold.operation ? "Hold" : release === visit.id ? "Release" : "Acquire";
      const resource = hold.resource + (hold.pool ? " from " + hold.pool : "");
      lines.push(`${action} ${metric(hold.units)} × ${resource} · reserved ${span(hold.acquired_at_milliseconds,hold.released_at_milliseconds)} at ${cell}`);
    }
    cells(times,[metric(copy),lines.join("\n")]);
  }
}
function sewingRunSheet(cell, operation, copies, visits) {
  const parent = $("sewRunDetail"), { pass, sides, source_span: span } = operation, plan = cell.plan;
  const line = (tag, value, style) => {
    const node = document.createElement(tag); node.textContent = value;
    if (style) node.className = style;
    parent.append(node);
  };
  const scope = copies ? (copies.length ? "Copy IDs " + copies.join(", ") : "Reference only · no assigned copies") :
    plan.production ? `All ${plan.production.production_copies} copies` : "One garment";
  line("p", [cell.cell && "Cell " + cell.cell, plan.options?.machine?.id, scope].filter(Boolean).join(" · "), "run-scope");
  line("h3", pass.id ? `${pass.id} · ${pass.seam} seam` : `Seam ${pass.seam}`);
  line("p", pass.after?.length ? "After " + pass.after.join(", ") : "No declared predecessors");
  line("p", `Needle ${pass.needle} · Thread ${pass.thread}`);
  line("p", `${metric(operation.stack_mm)} mm uncompressed stack · ${metric(pass.stitches_per_minute)} stitches/min`);
  const foot = operation.presser_foot;
  if (foot) {
    line("p", `Under the presser foot at ${metric(foot.pressure_pa)} Pa (${foot.closure ? "from clearance" : "specified"}, ` +
      `${foot.loading_branch}) · ${metric(foot.nominal_stack_mm)} mm nominal · ${metric(foot.stack_mm)} mm used for checks`);
  }
  for (const [i, side] of (sides || []).entries()) {
    const material = plan.materials?.[side.material_sha256]?.id;
    line("h4", [i ? "B" : "A", side.reference, material].filter(Boolean).join(" · "));
    const length = span ? span.sewn_lengths_mm[i] : i ? operation.stations.len_b : operation.stations.len_a;
    const limits = span ? ` · source fraction ${span.source_ranges[i].join("–")}` : "";
    const ply = operation.assembly ? `Stack layer ${operation.assembly.side_layers[i] + 1}` :
      `${pass.plies[i]} × ${metric(side.thickness_mm)} mm${side.uses_thickness_upper_bound ? " (upper bound)" : ""}`;
    line("p", `${ply} · minimum allowance ${metric(side.allowance_mm)} mm · ${metric(length)} mm path${limits}`);
    if (operation.path) {
      const offset = pass.stitch_path.offset_mm[i];
      line("p", `Offset ${Math.abs(offset)} mm ${offset < 0 ? "into allowance" : "into piece"}` +
        ` · cut clearance ${metric(operation.path.minimum_cut_clearance_mm[i])} mm`);
    }
  }
  if (operation.assembly) {
    // A folded instance can appear more than once. Keep the actual region order.
    const layers = table(parent, "Stack from bottom to top", ["Layer", "Source region", "Public face", "mm"]);
    for (const [i, layer] of operation.assembly.layers.entries()) {
      cells(layers, [String(i + 1), `${layer.instance} · ${layer.region}`, layer.public_face_up ? "Up" : "Down",
        metric(layer.thickness_mm) + (layer.uses_thickness_upper_bound ? " upper bound" : "")]);
    }
  }
  // Legacy plans omit runs. Their only traversal is the complete forward seam.
  const runs = operation.runs ?? (plan.schema === "ftx-sewing-plan/1" ? [{
    phase: "seam", direction: "forward", from_station: 0, to_station: operation.stations.a.length - 1,
    stitch_intervals: operation.stitch_intervals, feed_seconds: operation.feed_seconds
  }] : []);
  if (runs.length) {
    const travel = table(parent, "Travel per copy", ["Run", "Stations", "Intervals", "Feed (s)"]);
    const phases = { start_lock_out: "Start lock", start_lock_return: "Start return", seam: "Seam",
      end_lock_out: "End lock", end_lock_return: "End return" };
    for (const run of runs) {
      cells(travel, [`${phases[run.phase] ?? run.phase} · ${run.direction}`,
        `${run.from_station} → ${run.to_station}`, metric(run.stitch_intervals), metric(run.feed_seconds)]);
    }
  }
  line("p", `${metric(operation.stitch_intervals)} intervals · ${metric(operation.feed_seconds)} s continuous feed per copy`, "run-totals");
  sewingVisitTimes(parent, cell, visits);
  line("p", "Station numbers start at 0 on both sources. Feed excludes setup and handling. Preview is not to scale. " +
    "For review only. Seam quality is unverified. No hardware execution is authorized.", "run-scope");
  if (plan.pattern_sha256) line("p", "Pattern SHA-256 " + plan.pattern_sha256, "run-scope");
  $("sewOperationSheet").hidden = false;
}
function describeSewingPreviewSelection() {
  const cell = currentSewingPreviewCell(), operation = currentSewingPreviewOperation();
  $("sewRunDetail").replaceChildren(); $("sewOperationSheet").hidden = true;
  if (!cell) {
    $("sewPreviewSummary").textContent = "Choose an explicit production cell to inspect its own retained source operations.";
    return;
  }
  if (!operation) {
    $("sewPreviewSummary").textContent = "Choose a retained operation. Separate passes over the same seam keep their own operation identities.";
    return;
  }
  const id = operation.pass.id ?? operation.pass.seam;
  const visits = cell.visits?.filter(row => row.operation_id === id);
  const copies = visits ? [...new Set(visits.map(row => row.copy))] : cell.copies;
  sewingRunSheet(cell, operation, copies, visits);
  $("sewPreviewSummary").textContent = `${id} on source seam ${operation.pass.seam}. ` +
    (copies ? (copies.length ? `Selected garment copy IDs: [${copies.join(", ")}]. ` : "No selected garment copies use this cell and operation; its retained source geometry is available for inspection. ") : "Reference geometry for this operation. ") +
    (sewingPreviewSource.selected ? "The preview uses the exact selected recipe options." : "The preview uses the exact evaluated sewing options.");
}
function refreshSewingPreviewOperations() {
  const select = $("sewPreviewOperation"); select.replaceChildren();
  const placeholder = document.createElement("option"); placeholder.value = "";
  placeholder.textContent = "Choose a sewing operation"; select.append(placeholder);
  for (const row of currentSewingPreviewCell()?.plan?.seams || []) {
    const option = document.createElement("option"), id = row.pass.id ?? row.pass.seam;
    option.value = id; option.textContent = `${id} — source seam ${row.pass.seam}`; select.append(option);
  }
  select.value = ""; describeSewingPreviewSelection();
}
function retainSewingPreview(result, request) {
  const inputs = request?.sewingInputs, selected = !!result.selection;
  const plan = result.plan ?? result.program?.plan;
  const options = selected ? result.selection.selected_options_json : inputs?.options;
  if (!inputs || typeof inputs.pattern !== "string" || typeof options !== "string" || !plan) return;
  sewingPreviewSource = { pattern: inputs.pattern, options, selected,
    requiresCell: !!(plan.production?.routing || plan.production?.parallel), cells: sewingPreviewCells(plan) };
  $("sewPreviewControls").hidden = false;
  $("sewPreviewCellLabel").hidden = !sewingPreviewSource.requiresCell;
  const select = $("sewPreviewCell"); select.replaceChildren();
  const placeholder = document.createElement("option"); placeholder.value = "";
  placeholder.textContent = "Choose a production cell"; select.append(placeholder);
  for (const cell of sewingPreviewSource.cells) {
    if (cell.cell === null) continue;
    const option = document.createElement("option"); option.value = cell.cell;
    option.textContent = `${cell.cell} — ${cell.copies?.length ? `garment copy IDs [${cell.copies.join(", ")}]` : "no selected garment copies"}`;
    select.append(option);
  }
  select.value = ""; refreshSewingPreviewOperations();
}
function sewingResult(parent, r) {
  if (r.selection) {
    sewingSelection(parent, [{ key: "Current bound pattern", sewing_selection: { status: "available", result: r.selection.report } }]);
    if (!r.program && !r.plan) {
      const note = document.createElement("p");
      note.textContent = "No complete sewing candidate was selected. Review the retained trials and source-qualified repairs; no stitch program was produced.";
      parent.append(note);
      return { schema: r.selection.report.schema, selected: false,
        search_complete: r.selection.report.search_complete, budget_exhausted: r.selection.report.budget_exhausted,
        unresolved_trials: r.selection.report.unresolved_trials, hardware_execution_authorized: false };
    }
    r = r.program ?? r;
  }
  const plan = r.plan, production = plan?.production, parallel = production?.parallel, routing = production?.routing;
  if (plan && !r.stitches) {
    const note = document.createElement("p");
    note.textContent = r.expansionRefusal ?
      `Stitch expansion refused (“${r.expansionRefusal}”). The limit is 250,000 intervals. No stitch file was produced. ` :
      "Plan only. Stitch expansion was not requested. ";
    note.textContent += "Download the plan and original inputs below or inspect a single operation.";
    parent.append(note);
  }
  const order = parallel || routing ? null : production?.ordering || plan?.ordering;
  if (!order && !parallel && !routing && plan?.seams.length) {
    const operations = table(parent, "Sewing order for one garment",
      ["Position", "Operation", "Source seam", "Required predecessors", "Stitch intervals", "Feed (s)"]);
    for (const [index, row] of plan.seams.entries()) {
      cells(operations, [String(index + 1), row.pass.id ?? row.pass.seam, row.pass.seam,
        row.pass.after?.join(", ") || "None declared", metric(row.stitch_intervals), metric(row.feed_seconds)]);
    }
  }
  if (order) {
    const counts = table(parent, "Sewing setup changes — declared needle and thread identities",
      ["Schedule", "Needle changes", "Thread changes", "Total changes"]);
    for (const [label, changes] of [[order.baseline_replaced ? "Feasible replacement baseline" : "Original dependency order", order.baseline_changes],
      ["Selected order", order.selected_changes]]) {
      cells(counts, [label, metric(changes.needle_changes), metric(changes.thread_changes), metric(changes.total_changes)]);
    }
    const operations = table(parent, production ? "Selected cross-garment sewing order" : "Selected sewing operation order",
      ["Position", "Operation", "Source seam", "Needle", "Thread", "Required predecessors"]);
    const selected = production ? order.selected_order.map(id => {
      const operation = production.operations.find(o => o.id === id);
      return { ...plan.seams[operation.seam_index], productionOperation: operation };
    }) : plan.seams;
    for (const [i, row] of selected.entries()) {
      const pass = row.pass;
      cells(operations, [metric(i + 1), row.productionOperation?.id || pass.id || pass.seam,
        pass.seam, pass.needle, pass.thread, (row.productionOperation?.after || pass.after).join(", ") || "None declared"]);
    }
    const note = document.createElement("p");
    const objective = order.handling_timing ? "declared setup plus handling duration" :
      order.timing ? "declared setup duration" : "setup-change count";
    note.textContent = (order.optimality_proven ?
      `Minimum ${objective} proven for the declared operations, dependencies, initial setup${production?.workholding ? " and finite fixtures" : ""}. ` :
      `Best complete feasible schedule found; minimum ${objective} has not been proven. `) +
      (order.budget_exhausted ? "The search reached its declared work limit. " : "") +
      (order.handling_timing ? "Needle and thread changes remain separate counts; declared handling is included in the joint duration objective. " :
        "Needle and thread changes each count once. Handling, rethreading duration, assembly access and total manufacturing time are not inferred. ") +
      ((plan.options.production?.ordering || plan.options.ordering).initial_setup ? "The supplied initial setup is included in the counts." :
        "No initial setup was supplied, so installing the first setup is not counted.");
    parent.append(note);
    detail(parent, "Baseline order, selected order and bounded search result", order);
  }
  sewingWorkholding(parent, plan);
  sewingHandling(parent, plan);
  sewingParallel(parent, plan);
  sewingRouting(parent, plan);
  if (!parallel?.cell_plans?.length && !routing) sewingAccess(parent, plan);
  if (plan?.seams.some(row => row.source_span)) {
    const spans = table(parent, routing?.reference_scope ? "Seed-route partial-seam reference — one garment" :
      "Partial-seam operations — original source correspondence",
      ["Operation", "Source seam", "Side A range", "Side B range", "Full source lengths (mm)", "Traveled lengths (mm)", "Direction"]);
    for (const row of plan.seams) {
      const span = row.source_span, range = side => span ? `[${span.source_ranges[side].map(metric).join(", ")}]` : "Whole seam";
      cells(spans, [row.pass.id || row.pass.seam, row.pass.seam, range(0), range(1),
        span ? span.source_lengths_mm.map(metric).join(" / ") : "See full seam stations",
        span ? span.sewn_lengths_mm.map(metric).join(" / ") : "See full seam stations", row.pass.direction]);
      if (span) detail(parent, `${row.pass.id || row.pass.seam}: retained source span`, span);
    }
    const note = document.createElement("p");
    note.textContent = "Ranges are fractions of each original seam side in paired traversal order; side B includes the seam's reverse setting. " +
      "The planner checks complete coverage on both source sides. Overlapping passes can reinforce a join. " +
      "These ranges preserve the declared notch correspondence and do not authorize a physical fold transition or machine execution.";
    parent.append(note);
  }
  if (plan?.consumables) sewingConsumablesComparison(parent,
    [{ key: "Selected sewing plan", sewing: { status: "available", result: plan } }]);
  return { schema: r.schema ?? plan?.schema, stitches: r.stitches?.length, production_copies: production?.production_copies,
    planned_intervals: production?.stitch_intervals ?? plan?.stitch_intervals, expansion_refusal: r.expansionRefusal,
    feed_seconds: production?.feed_seconds ?? plan?.feed_seconds,
    setup_seconds: order?.timing ? order.timing.selected_setup_milliseconds / 1000 : undefined,
    feed_and_setup_seconds: order?.timing?.feed_and_setup_seconds,
    handling_seconds: order?.handling_timing ? order.handling_timing.selected_handling_milliseconds / 1000 : undefined,
    modeled_production_seconds: order?.handling_timing?.selected_modeled_production_seconds,
    parallel_makespan_seconds: parallel ? parallel.selected.makespan_milliseconds / 1000 : undefined,
    parallel_lower_bound_seconds: parallel ? parallel.lower_bound_makespan_milliseconds / 1000 : undefined,
    parallel_optimality_proven: parallel?.optimality_proven,
    parallel_search_work: parallel?.search_nodes,
    parallel_scheduled_feed_milliseconds: parallel?.feed_time_search?.selected_feed_milliseconds,
    parallel_feed_lower_bound_milliseconds: parallel?.feed_time_search?.lower_bound_feed_milliseconds,
    parallel_feed_optimality_proven: parallel?.feed_time_search?.optimality_proven,
    parallel_calendar_resources: parallel?.availability_calendars ? Object.keys(parallel.availability_calendars.resources).length : undefined,
    parallel_calendar_order_scope: parallel?.calendar_order_scope,
    parallel_operator_order_scope: parallel?.shared_operator?.serial_order_scope,
    parallel_operator_search_nodes: parallel?.shared_operator?.search_nodes,
    parallel_operator_search_complete: parallel?.shared_operator?.search_complete,
    parallel_operator_pool: parallel?.shared_operator?.operators?.length ? parallel.shared_operator.operators : undefined,
    routed_makespan_seconds: routing ? routing.selected.makespan_milliseconds / 1000 : undefined,
    routed_lower_bound_seconds: routing ? routing.lower_bound_makespan_milliseconds / 1000 : undefined,
    routed_optimality_proven: routing?.optimality_proven,
    routed_search_work: routing?.search_nodes,
    routed_calendar_resources: routing?.availability_calendars ? Object.keys(routing.availability_calendars.resources).length : undefined,
    independent_transfer_resources: routing?.transfer_pool ?
      [routing.transfer_pool.primary, ...(routing.transfer_pool.policy?.additional_resources || [])]
        .filter(resource => resource && !resource.attending_worker).length : undefined,
    worker_owned_transfer_resources: routing?.transfer_pool?.policy?.model === "qualified_unloaded_transfer_resources/1" ?
      [routing.transfer_pool.primary, ...(routing.transfer_pool.policy.additional_resources || [])]
        .filter(resource => resource?.attending_worker).length : undefined,
    eligible_attending_workers: routing?.attending_labor?.policy?.model === "eligible_full_operation_attendance/1" ?
      routing.attending_labor.policy.workers.length : undefined,
    bounded_staging_enforced: routing?.bounded_staging ? true : undefined,
    garment_transfers: routing?.selected?.transfers?.length,
    transfer_seconds: routing ? routing.selected.transfer_milliseconds / 1000 : undefined,
    setup_changes: order?.selected_changes,
    ordering_objective: order ? (order.handling_timing ? "minimize_production_time" :
      order.timing ? "minimize_setup_time" : "minimize_setup_changes") : undefined,
    ordering_optimality_proven: order?.optimality_proven,
    finite_workholding_enforced: (routing ? routing.workholding : parallel ? parallel.selected.cells.some(cell => cell.schedule?.workholding) : production?.workholding) ? true : undefined,
    shared_fixture_pools_enforced: (routing?.workholding?.shared_workholding || parallel?.shared_workholding) ? true : undefined,
    planar_access_checked_operations: (routing ? new Set(routing.selected.operations
      .filter(operation => routing.cell_plans.find(source => source.cell === operation.cell)?.plan.seams[operation.seam_index]?.access)
      .map(operation => JSON.stringify([operation.cell, operation.seam_index]))).size : parallel?.cell_plans?.length ? parallel.selected.cells
      .filter(cell => cell.copies.length).reduce((count, cell) => count +
        (parallel.cell_plans.find(source => source.cell === cell.cell)?.plan.seams.filter(row => row.access).length || 0), 0) :
      plan?.seams?.filter(row => row.access).length) || undefined,
    search_nodes: order?.search_nodes, hardware_execution_authorized: plan?.hardware_execution_authorized };
}
function permanentStretchResult(parent, r) {
  const c = r.calibration, d = c.diagnostics;
  const recovery = c.input.material.membrane_relaxation;
  const identifiedRecovery = c.input.joint_relaxation;
  const joint = Boolean(identifiedRecovery || recovery?.parallel_plasticity);
  const decision = document.createElement("p");
  decision.textContent = `Permanent-stretch identification: ${c.status}. Held-out replay: ${c.check_status}. ` +
    c.decision_reasons.join(" ") + (c.check_refusal ? ` ${c.check_refusal.message}` : "");
  parent.append(decision);
  const errors = table(parent, "Cyclic load errors — independent whole histories",
    ["Partition", "Observed components", "Scaled RMS", "Scaled peak"]);
  for (const [name, quality] of [["Fit", c.fit], [`Held out: ${c.check_status}`, c.check]]) {
    cells(errors, [name, metric(quality?.components), metric(quality?.rms_scaled), metric(quality?.peak_scaled)]);
  }
  const parameters = table(parent, "Selected FIT coefficients and declared search bounds",
    ["Material direction", "Yield (N/m)", "Yield search range (N/m)", "Hardening (N/m)", "Hardening search range (N/m)"]);
  const domain = table(parent, "Source-declared total and accumulated Green-strain limits",
    ["Material direction", "Total strain limit", "Accumulated plastic-strain limit"]);
  const sourceQuantity = q => q ? `${metric(q.value)} ${q.unit}` : "Unknown";
  for (const [i, axis] of ["warp", "weft", "shear"].entries()) {
    const name = ["Warp / wale", "Weft / course", "Engineering shear"][i];
    const bounds = values => `[${values.map(metric).join(", ")}]`;
    cells(parameters, [name, metric(c.parameters?.yield_n_m[i]), bounds(c.input.yield_bounds_n_m[i]),
      metric(c.parameters?.hardening_n_m[i]), bounds(c.input.hardening_bounds_n_m[i])]);
    const properties = c.input.material.properties;
    cells(domain, [name, sourceQuantity(properties[`membrane_strain_limit_${axis}`]),
      sourceQuantity(properties[`membrane_accumulation_limit_${axis}`])]);
  }
  if (joint) {
    if (identifiedRecovery) {
      const spectrum = table(parent, "Jointly identified recovery — selected FIT coefficients",
        ["Branch / coefficient", "Selected value", "Search range", "FIT sensitivity per unit", "At search bound"]);
      const selected = c.parameters?.relaxation, diagnostics = d.joint_relaxation;
      for (const [i, label, value, bounds] of [
        [0, "Equilibrium-tensor stiffness ratio", selected?.stiffness_ratio, identifiedRecovery.stiffness_ratio_bounds],
        [1, "Relaxation time (s)", selected?.relaxation_time_seconds, identifiedRecovery.relaxation_time_bounds_seconds]
      ]) cells(spectrum, [`${identifiedRecovery.branch_id}: ${label}`, metric(value),
        `[${bounds.map(metric).join(", ")}]`,
        d.sensitivity_evaluated ? metric(diagnostics?.parameter_sensitivity[i]) : "Not evaluated",
        d.sensitivity_evaluated ? (diagnostics?.at_bounds[i] ? "Yes" : "No") : "Not evaluated"]);
      detail(parent, "Joint model, fixed material properties and original sources",
        { joint_relaxation: identifiedRecovery, fixed_properties: c.input.material.properties,
          replaced_recovery: recovery, sources: c.input.material.sources });
    } else {
      const spectrum = table(parent, "Delayed recovery — independently supplied, held fixed during identification",
      ["Branch", "Stiffness definition", "Relaxation time", "Time evidence", "Time source"]);
      for (const branch of recovery.branches || []) cells(spectrum,
        [branch.id, `Equilibrium-tensor ratio: ${sourceQuantity(branch.stiffness_ratio)}`,
          sourceQuantity(branch.relaxation_time), branch.relaxation_time.evidence, branch.relaxation_time.source]);
      for (const branch of recovery.orthotropic_branches || []) cells(spectrum,
        [branch.id, ["warp", "weft", "coupling", "shear"].map(axis =>
          `${axis}: ${sourceQuantity(branch.stiffness[axis])}`).join("; "),
          sourceQuantity(branch.relaxation_time), branch.relaxation_time.evidence, branch.relaxation_time.source]);
      detail(parent, "Fixed recovery spectrum, joint-network qualification and original sources",
        { recovery, sources: c.input.material.sources });
    }
    const endings = new Map();
    for (const prediction of c.predictions || []) if (prediction.parallel_history) endings.set(prediction.experiment, prediction);
    if (endings.size) {
      const histories = table(parent, "Final recorded state of each independent history — work per reference area",
        ["History / partition", "Equilibrium storage (J/m²)", "Maxwell storage (J/m²)", "Total storage (J/m²)",
          "Plastic loss (J/m²)", "Dashpot work (J/m²)"]);
      for (const prediction of endings.values()) {
        const state = prediction.parallel_history;
        cells(histories, [`${prediction.experiment} / ${prediction.partition}`, metric(prediction.stored_j_m2),
          metric(state.maxwell_stored_j_m2), metric(state.total_stored_j_m2),
          metric(prediction.plastic_dissipation_j_m2), metric(state.maxwell_dissipation_j_m2)]);
      }
    }
  }
  const work = table(parent, "Identification work and FIT excitation", ["Diagnostic", "Value"]);
  for (const row of [
    ["Completed / attempted starts", `${metric(d.starts_completed)} / ${metric(d.starts_attempted)}`],
    ["Forward evaluations / limit", `${metric(d.evaluations)} / ${metric(d.evaluation_limit)}`],
    ["Reserved history nodes / limit", `${metric(d.history_steps)} / ${metric(d.history_step_limit)}`],
    ["Refused forward trials", metric(d.trials_refused)],
    ["FIT excitation pivot", d.sensitivity_evaluated ? metric(d.excitation_pivot) : "Not evaluated"]
  ]) cells(work, row);
  if (identifiedRecovery) cells(work, ["Joint Maxwell branch-node advances (included above)", metric(d.joint_relaxation?.branch_steps)]);
  else if (joint) cells(work, ["Fixed Maxwell branch-node advances (included above)", metric(d.fixed_maxwell_branch_steps)]);
  const integration = c.material?.membrane_relaxation?.integration ?? identifiedRecovery?.integration ?? recovery?.integration;
  if (integration && integration !== "backward_euler") {
    const scheme = document.createElement("p");
    scheme.textContent = `Time integration scheme: ${integration}.` +
      (integration === "exact_exponential" ? " Fitted and replayed Maxwell recovery uses step-size-invariant exact piecewise-linear Prony integration." : "");
    parent.append(scheme);
  }
  const note = document.createElement("p");
  note.textContent = (identifiedRecovery ?
    "Six permanent-stretch and hardening coefficients and one Maxwell stiffness ratio and recovery time are identified together. " +
    "The FIT excitation check includes all eight unknowns; a locally unresolved combination cannot publish a material. " +
    "Every trial advances both histories at every recorded node, including nodes with unobserved forces. " +
    "The supplied equilibrium elasticity, domains and network interpretation remain fixed. " : joint ?
    "Only the six permanent-stretch and hardening coefficients are identified. The independently qualified Maxwell spectrum stays fixed. " +
    "Recorded elapsed times advance its delayed-recovery state, including nodes with unobserved forces; residuals compare the total parallel-network load. " :
    "The shared rate-independent law follows every recorded loading, unloading and reversal node, including nodes with unobserved forces. ") +
    "Strains are raw material-frame Green strain; loads are second-Piola sheet resultants in N/m. " +
    "FIT chooses the coefficients before CHECK replay. Search ranges, force scales and local sensitivity are not confidence intervals or a proof of global uniqueness. " +
    "Applicability limits remain supplied source observations; the fitter does not infer them from the largest load. Fitted coefficients remain estimates." +
    (joint ? " Equilibrium and Maxwell storage remain separate from plastic loss and physical dashpot work; none is automatically injected as heat." : "");
  parent.append(note);
  detail(parent, "Complete source histories, permanent strain, stored energy, dissipation and residuals", c);
  return { response: identifiedRecovery ? "Joint permanent stretch and delayed-recovery identification" :
    joint ? "Permanent stretch with independently characterized delayed recovery" :
    "Permanent stretch and directional hardening", status: c.status,
    ...(integration && integration !== "backward_euler" ? { integration } : {}),
    held_out: c.check_status, input_sha256: c.input_sha256, material_id: r.selection?.id,
    allow_estimates: r.selection?.allow_estimates,
    mechanical_coefficients_available: r.material?.capabilities.mechanical_coefficients?.ready === true,
    mechanics_refusal: r.material?.capabilities.mechanical_coefficients?.refusal,
    next: r.selection ? "Review capabilities, then assign the identified selection above and bind the pattern." :
      "Review the retained diagnostics and source histories. No identified selection is available to assign." };
}
function areaCalibrationResult(parent, c) {
  const area = c.material?.membrane_response?.area_response, fittedRange = c.fitted_area_ratio_range;
  const declared = c.input.area_response?.area_ratio_range;
  const inherited = c.input.material?.membrane_response?.area_response?.area_ratio_range;
  if (!area && !fittedRange && !declared && !inherited) return;
  const preserved = c.input.area_response?.mode === "preserve";
  if (area) {
    const parameters = table(parent, preserved ? "Area coefficients — preserved source observations" :
      "Area coefficients — joint identification", ["Energy term", "Coefficient", "Unit", "Evidence", "Source"]);
    for (const [label, quantity] of [["(J − 1)²", area.quadratic], ["(ln J)²", area.log_squared]]) {
      cells(parameters, [label, metric(quantity.value), quantity.unit, quantity.evidence, quantity.source]);
    }
    const conditions = document.createElement("p");
    conditions.textContent = `Area specimen: ${area.conditions.specimen}. Conditioning: ${area.conditions.conditioning}.`;
    parent.append(conditions);
    detail(parent, "Area response, complete applicability conditions and source evidence", {
      response: area,
      sources: Object.fromEntries([...new Set([area.quadratic.source, area.log_squared.source])]
        .map(source => [source, c.material.sources?.[source] ?? null]))
    });
  }
  const domain = table(parent, "Physical area ratio J — applicability", ["Domain", "Minimum J", "Maximum J"]);
  if (declared) cells(domain, ["Admissible input domain", ...declared.map(metric)]);
  if (inherited) cells(domain, [declared ? "Inherited material domain" : "Admissible input domain", ...inherited.map(metric)]);
  if (fittedRange) cells(domain, ["FIT observations and undeformed reference", ...fittedRange.map(metric)]);
  if (area) cells(domain, ["Published material domain", ...area.area_ratio_range.map(metric)]);
  if (c.parameter_count != null) {
    const excitation = table(parent, "Joint identification diagnostics", ["Diagnostic", "Value"]);
    cells(excitation, ["Identified coefficients", metric(c.parameter_count)]);
    cells(excitation, ["Normalized FIT excitation pivot", metric(c.excitation_pivot)]);
  }
  const note = document.createElement("p");
  note.textContent = "J is deformed area divided by reference area. " + (preserved ?
    "The area coefficients, source evidence and area-ratio interval are retained from the supplied material. " :
    fittedRange ? "FIT observations determine the area coefficients and their supported J range, including the undeformed reference. CHECK cannot widen that range. " :
      "Only an accepted result publishes area coefficients and a supported J range. ") +
    (declared && inherited ? "Trials must satisfy both the declared and inherited J intervals. " : "") +
    "The area domain also intersects the directional Green-strain limits. An area-energy response does not impose constant area.";
  parent.append(note);
}
function stripExtensometerColumns(operator) {
  const names = {
    edge_chord: "Euclidean edge chord", edge_projection: "Signed edge projection",
    material_chord: "Euclidean material chord", material_projection: "Signed material projection"
  };
  const materialPoints = operator.kind === "material_chord" || operator.kind === "material_projection";
  const locations = materialPoints ?
    `[${operator.start_fraction.map(metric).join(", ")}] → [${operator.end_fraction.map(metric).join(", ")}]` :
    metric(operator.station_fraction);
  return [names[operator.kind] ?? operator.kind, locations,
    operator.axis?.map(metric).join(", ") || "Not applicable"];
}
function stripCalibrationResult(parent, r) {
  const c = r.calibration, family = c.input.response_family, nonlinear = c.input.nonlinear,
    coupled = c.input.coupled_knit;
  const quality = table(parent, "Clamped strip observations — independent partitions",
    ["Partition", "Observed channels", "Scaled RMS", "Scaled peak"]);
  for (const [name, q] of [["FIT", c.fit], ["CHECK", c.check]]) {
    cells(quality, [name, metric(q?.components), metric(q?.rms_scaled), metric(q?.peak_scaled)]);
  }
  const area = c.input.area_response, scalarArea = area && !family && !nonlinear;
  const parameterTitle = area?.mode === "identify" ? scalarArea ? "scalar base and physical-area coefficients" :
    "directional and physical-area coefficients" :
    scalarArea ? "scalar orthotropic base coefficients" :
    nonlinear ? "nonlinear sheet tangents and coupling" :
    family ? "nonlinear shape scales and coupling" :
    coupled ? "selected coupled knit coefficients" : "orthotropic sheet coefficients";
  const parameters = table(parent, `${c.accepted ? "Identified" : "Candidate"} ${parameterTitle}`,
    ["Coefficient", "Value", "Unit", "Search minimum", "Search maximum"]);
  const descriptors = c.parameter_descriptors ?? [
    {label:"Warp / wale stiffness",unit:"N/m"},
    {label:"Weft / course stiffness",unit:"N/m"},
    {label:"Major Poisson ratio",unit:"1"},
    {label:"Shear stiffness",unit:"N/m"}
  ];
  const parameterBounds = c.parameter_bounds?.length ? c.parameter_bounds : c.input.parameter_bounds;
  for (const [i, descriptor] of descriptors.entries()) {
    cells(parameters, [descriptor.label, metric(c.parameters[i]), descriptor.unit,
      ...parameterBounds[i].map(metric)]);
  }
  if (coupled) {
    const selected = new Set(descriptors.map(d => d.id));
    const complete = table(parent, "Complete coupled knit candidate — fitted and fixed prior values",
      ["Coefficient", "Value", "Unit", "Basis"]);
    for (const id of ["q11", "q22", "q12", "q66", "c1111", "c2222", "c1122", "kappa_jam",
      "e1_jam", "e2_jam", "gamma_jam"]) {
      const hull = ["e1_jam", "e2_jam", "gamma_jam"].includes(id);
      cells(complete, [id, metric(c.coupled_knit_parameters?.[id]), hull ? "1" : "N/m",
        selected.has(id) ? "Fitted coordinate" : hull ? "Fixed prior jamming limit" : "Fixed prior coefficient"]);
    }
    const support = table(parent, "Coupled knit — declared trial strain support",
      ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
    for (const [i, axis] of ["Wale (E11)", "Course (E22)", "Engineering shear (2 E12)"].entries()) {
      cells(support, [axis, ...coupled.green_strain_range[i].map(metric)]);
    }
    const scope = document.createElement("p");
    scope.textContent = "This conditional fit identifies only the named coefficients of the production quartic and jamming-barrier law. " +
      "Every other coefficient and the entire jamming hull remain the supplied prior. " +
      "Prior estimates need separate consent. CHECK never selects coefficients or enlarges FIT support. " +
      "An accepted membrane remains an estimate; missing biaxial evidence, bending, friction and yarn-slip history are not identified.";
    parent.append(scope);
    detail(parent, "Declared coupled knit prior and source conditions", c.input.material?.knit_response?.membrane);
  }
  if (scalarArea) {
    const support = table(parent, "Scalar base — declared trial strain support",
      ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
    for (const [i, axis] of ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"].entries()) {
      cells(support, [axis, ...area.scalar_green_strain_range[i].map(metric)]);
    }
    const scope = document.createElement("p");
    scope.textContent = "The four scalar coefficients describe the orthotropic base; physical-area energy is a separate contribution. " +
      "The base Poisson ratio is not the transverse response of the combined law. " +
      "These signed intervals constrain trials. Published support comes from FIT element strains and production replay.";
    parent.append(scope);
  }
  if (nonlinear) {
    const knots = table(parent, "Declared nonlinear Green-strain intervals",
      ["Material direction", "Fixed strain knots", "Independent tangent intervals"]);
    for (const [i, axis] of ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"].entries()) {
      cells(knots, [axis, nonlinear.strain_knots[i].map(metric).join(", "),
        metric(nonlinear.tangent_bounds[i].length)]);
    }
    const scope = document.createElement("p");
    scope.textContent = "Every declared signed interval has its own fitted positive tangent. " +
      "The fixed knots are caller-supplied model choices; no compression branch or symmetry is inferred. " +
      "Accepted curves retain only the strain support established by FIT and verified by production replay.";
    parent.append(scope);
  }
  if (family) {
    const scope = document.createElement("p");
    scope.textContent = "The warp, weft and shear curve shapes and strain knots were supplied by the request. " +
      "The fit identifies three dimensionless shape scales and signed normal coupling in N/m" +
      (area?.mode === "identify" ? ", jointly with the two physical-area coefficients. " : ". ") +
      "It does not identify the curve shapes or impose area preservation. Shape evidence, acquisition observations and fitted outputs require their separate permissions.";
    parent.append(scope);
    detail(parent, "Declared nonlinear response shapes and source evidence", family);
  }
  if (area) {
    const scope = document.createElement("p");
    scope.textContent = area.mode === "identify" ?
      "The physical-area coefficients participate in the same joint fit, excitation and work limits. " +
        "Their declared J domain and FIT-only strain support remain authoritative; search bounds are not confidence intervals. " +
        (!c.input.material?.membrane_response?.area_response ? "No prior area coefficients were supplied." : "") :
      "The physical-area coefficients, J domain and source evidence remain fixed while directionality is identified.";
    parent.append(scope);
    const model = c.input.material?.membrane_response?.area_response;
    if (model) detail(parent, "Declared physical-area model and source conditions", model);
  }
  const geometry = table(parent, "Actual strip geometry and declared width comparison",
    ["Experiment", "Partition", "Width (m)", "Free gauge (m)", "Warp axis [across, along]", "Authored mesh cells", "Width observation"]);
  for (const e of c.input.experiments) {
    const observed = [];
    if (e.observations.some(o => o.mid_width != null)) observed.push("Chord at half the reference gauge");
    if (e.observations.some(o => o.extensometers?.length)) observed.push("Declared extensometers (see below)");
    cells(geometry, [e.id, e.partition, metric(e.fixture.width_m), metric(e.fixture.gauge_length_m),
      e.fixture.warp_axis.map(metric).join(", "), e.fixture.cells.join(" × "),
      observed.join("; ") || "Not observed"]);
  }
  if (c.input.experiments.some(e => e.observations.some(o => o.extensometers?.length))) {
    const measured = table(parent, "Declared extensometer acquisitions",
      ["Experiment / observation", "Partition", "Channel", "Operator", "Reference station or [across, along] endpoints", "Projection axis [across, along]",
        "Observed value (m)", "Residual scale (m)"]);
    for (const e of c.input.experiments) for (const o of e.observations) for (const channel of o.extensometers || []) {
      cells(measured, [`${e.id} / ${o.id}`, e.partition, channel.id,
        ...stripExtensometerColumns(channel.operator),
        metric(channel.value_m), metric(channel.scale_m)]);
    }
  }
  const method = document.createElement("p"); method.textContent = c.input.method; parent.append(method);
  if (c.fitted_green_strain_range) {
    const domain = table(parent, "Observed material strain range in FIT element fields",
      ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
    for (const [i, axis] of ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"].entries()) {
      cells(domain, [axis, ...c.fitted_green_strain_range[i].map(metric)]);
    }
  }
  areaCalibrationResult(parent, c);
  const work = table(parent, "Inverse solve and excitation diagnostics", ["Diagnostic", "Value"]);
  for (const row of [
    ["Identification outcome", c.accepted ? "ACCEPTED" : "NOT ACCEPTED"],
    ["Stationary / attempted starts", `${c.starts.filter(s => s.converged).length} / ${c.starts.length}`],
    ["Normalized excitation pivot", metric(c.excitation_pivot)],
    ["Forward solves / limit", `${metric(c.forward_solves)} / ${metric(c.input.policy.max_forward_solves)}`],
    ...(c.input?.policy?.sensitivity === "adjoint" ? [["Sensitivity method", "Adjoint (implicit function theorem)"]] : []),
    ...(c.adjoint_solves > 0 ? [["Adjoint linear solves", metric(c.adjoint_solves)]] : []),
    ["Doubled-mesh change / limit", `${metric(c.mesh_change_peak_scaled)} / ${metric(c.input.policy.max_mesh_scaled)}`],
    ["Enforced-domain replay", c.domain_replay_verified ? "Verified" : "Not verified"]
  ]) cells(work, row);
  if (c.search_recovery) for (const row of [
    ["Refused exploratory solves", c.search_recovery.refused_forward_solves],
    ["Sensitivity interval halvings", c.search_recovery.sensitivity_halvings],
    ["One-sided sensitivity columns", c.search_recovery.one_sided_sensitivity_columns]
  ]) cells(work, [row[0], metric(row[1])]);
  const predictions = table(parent, "Actual refined strip predictions and observation residuals",
    ["Experiment / observation", "Partition", "Grip extension", "Force (N)", "Force residual (N)", "Mid-width (m)", "Width residual (m)"]);
  for (const p of c.predictions) cells(predictions, [`${p.experiment} / ${p.observation}`, p.partition,
    metric(p.state.extension_fraction), metric(p.state.force_n), metric(p.force_residual_n),
    metric(p.state.mid_width_m), p.width_residual_m == null ? "Not observed" : metric(p.width_residual_m)]);
  if (c.predictions.some(p => p.extensometers?.length)) {
    const measured = table(parent, "Refined extensometer predictions and residuals",
      ["Experiment / observation", "Partition", "Channel", "Operator", "Reference station or [across, along] endpoints", "Projection axis [across, along]",
        "Predicted value (m)", "Residual (m)"]);
    for (const p of c.predictions) for (const channel of p.extensometers || []) {
      cells(measured, [`${p.experiment} / ${p.observation}`, p.partition, channel.id,
        ...stripExtensometerColumns(channel.operator),
        metric(channel.predicted_m), metric(channel.residual_m)]);
    }
  }
  if (c.reasons.length) {
    const reasons = document.createElement("p"); reasons.textContent = c.reasons.join(" "); parent.append(reasons);
  }
  const note = document.createElement("p");
  note.textContent = "Each prediction solves the finite strip with clamped ends, free in-plane interior motion, and a prescribed planar quasistatic boundary. " +
    "Grip extension is not treated as uniform fabric strain. Edge measurements declare their reference station; material gauges declare both [across width, along gauge] reference fractions and follow the production triangles through refinement. " +
    "Each channel distinguishes a chord from a signed projection; no source contraction is mapped automatically. " +
    "This existing reversible law cannot supply hysteresis, damage or rate dependence. FIT determines the parameters before CHECK replay. " +
    "Search bounds, force scales and local sensitivity are not confidence intervals or a global uniqueness proof.";
  parent.append(note);
  detail(parent, "Decision, complete source acquisitions, physical grip reactions, deformed widths and residuals", c);
  return { response: coupled ? "Conditional coupled knit clamped strip" : nonlinear ? "Nonlinear interval clamped strip" : "Finite clamped strip", status: c.accepted ? "ACCEPTED" : "NOT ACCEPTED",
    held_out: c.check ? "Evaluated; inspect independent residuals and acceptance reasons" : "Not supplied",
    input_sha256: c.input_sha256, material_id: r.selection?.id,
    allow_estimates: r.selection?.allow_estimates,
    ...(c.input?.policy?.sensitivity === "adjoint" ? { sensitivity: "adjoint" } : {}),
    ...(c.adjoint_solves > 0 ? { adjoint_solves: c.adjoint_solves } : {}),
    mechanical_coefficients_available: r.material?.capabilities.mechanical_coefficients?.ready === true,
    mechanics_refusal: r.material?.capabilities.mechanical_coefficients?.refusal,
    next: r.selection ? "Review capabilities and model assumptions, then assign the identified selection and bind the pattern." :
      "Review the retained acquisition and fit diagnostics. No identified selection is available to assign." };
}
function measuredMechanicsResult(parent, r) {
  const c = r.calibration, friction = c.schema === "ftx-friction-calibration-report/1";
  const bending = c.schema === "ftx-bending-calibration-report/1";
  const pair = r.binding?.kind === "interface";
  const response = friction ? ({ pair: "Kinetic friction between two materials", self_contact: "Same-material kinetic friction",
    body: "Kinetic friction against a declared body counterface" })[c.input.target.kind] :
    bending ? "Directional bending and preferred curvature" : "Linear orthotropic stretch and shear";
  const errors = table(parent, friction ? "Observed sliding-force errors — independent acquisitions" :
    bending ? "Observed moment errors — independent partitions" : "Observed force errors — independent partitions",
  ["Partition", "Measured components", "Scaled RMS", "Scaled peak"]);
  for (const [name, quality] of [["Fit", c.fit], ["Held out", c.check]]) {
    cells(errors, [quality ? name : `${name}: not supplied`, metric(quality?.components), metric(quality?.rms_scaled), metric(quality?.peak_scaled)]);
  }
  if (friction) {
    const fitted = table(parent, "Effective isotropic kinetic coefficient", ["Target", "Coefficient", "Evidence", "Source"]);
    cells(fitted, [response, metric(c.coefficient.value), c.coefficient.evidence, c.coefficient.source]);
    const range = table(parent, "Observed FIT load and speed ranges", ["Observation", "Minimum", "Maximum"]);
    cells(range, ["Normal force (N)", ...c.fit_normal_n_range.map(metric)]);
    cells(range, ["Sliding speed (m/s)", ...c.fit_speed_m_s_range.map(metric)]);
    if (pair) {
      const admission = table(parent, "Exact contact pair and separate material readiness",
        ["Scope", "Source identity", "Coefficients admitted", "Reason"]);
      cells(admission, ["Contact interface", r.binding.interface.materials.join(" / "), r.readiness.ready ? "Yes" : "No",
        r.readiness.refusal?.message || "See the retained interface evidence"]);
      for (const sheet of r.readiness.sheets || []) cells(admission,
        ["Material mechanics", sheet.material_sha256, sheet.ready ? "Yes" : "No", sheet.refusal?.message || "Available"]);
    }
    const scope = document.createElement("p");
    scope.textContent = "These ranges describe the fitting observations; they do not enforce a runtime load or speed domain. " +
      "The fitted law describes constant isotropic kinetic friction, with no static-friction or condition-dependent response inferred. " +
      (pair ? "The pair has its own estimate admission. Its readiness does not establish either sheet's mechanical completeness or a successful garment simulation. " :
        c.input.target.kind === "body" ? "The declared counterface remains in the receipt; a tested surrogate does not establish human-skin behavior. " : "") +
      "Review the original acquisition sources and corrected forces before using the result.";
    parent.append(scope);
    detail(parent, "Exact contact binding, counterfaces and independent readiness", { binding: r.binding, readiness: r.readiness });
  } else {
    const directions = bending ? ["Warp / wale (κuu)", "Weft / course (κvv)", "Twist (2 κuv)"] :
      ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"];
    const matrix = table(parent, bending ? "Directional bending tensor (N·m)" : "Linear membrane stiffness tensor (N/m)",
      ["Response direction", ...directions]);
    for (const [i, row] of (bending ? c.bending_nm : c.stiffness_n_m).entries()) cells(matrix, [directions[i], ...row.map(metric)]);
    if (bending) {
      const preferred = table(parent, c.input.fit_preferred_curvature ? "Identified preferred curvature" : "Preferred curvature used by the fit",
        ["Material direction", "Preferred curvature (1/m)"]);
      for (const [i, direction] of directions.entries()) cells(preferred, [direction, metric(c.preferred_curvature_m_inv[i])]);
    } else {
      const domain = table(parent, "Strain domain from fitting observations", ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
      for (const [i, direction] of directions.entries()) cells(domain, [direction, ...c.fitted_strain_range[i].map(metric)]);
    }
    const excitation = document.createElement("p");
    excitation.textContent = `FIT excitation pivot: ${metric(c.excitation_pivot)}. ` + (bending ?
      "The fitted panel response retains independent seam bending and all unrelated material properties; missing properties remain unavailable." :
      "The fitted strain domain comes from FIT observations. CHECK observations do not widen it.");
    parent.append(excitation);
  }
  const note = document.createElement("p");
  note.textContent = "Scaled residuals use the source request's declared measurement scales, not confidence intervals. " +
    "An absent held-out partition is not a passed check. Fitted coefficients remain estimates; source identity does not authenticate the observations or establish measured garment fit.";
  parent.append(note);
  detail(parent, "Complete source observations, fitted response and independent residuals", c);
  return { response, material_id: r.selection?.id, allow_estimates: pair ? r.binding.interface.allow_estimates : r.selection?.allow_estimates,
    readiness: r.readiness, mechanical_coefficients_available: pair ? undefined : r.material?.capabilities.mechanical_coefficients?.ready === true,
    mechanics_refusal: pair ? undefined : r.material?.capabilities.mechanical_coefficients?.refusal,
    missing_mechanics: c.missing_mechanics, input_sha256: c.input_sha256,
    error_budgets: { max_rms_scaled: c.input.max_rms_scaled, max_peak_scaled: c.input.max_peak_scaled },
    next: pair ? "Assign the exact source materials to the garment, then stage this calibrated contact pair and bind. The inspected material selection is unchanged." :
      "Review capabilities, then assign the identified material selection and bind the pattern." };
}
function calibrationResult(parent, r) {
  if (r.calibration?.schema === "ftx-strip-calibration-report/1") return stripCalibrationResult(parent, r);
  if (["ftx-cylinder-calibration-report/1", "ftx-cylinder-calibration-report/2", "ftx-cylinder-calibration-report/3", "ftx-cylinder-calibration-report/4", "ftx-cylinder-calibration-report/5", "ftx-cylinder-calibration-report/6"].includes(r.calibration?.schema)) return cylinderCalibrationResult(parent, r);
  if (r.calibration?.schema === "ftx-membrane-plasticity-calibration-report/1") return permanentStretchResult(parent, r);
  if (["ftx-swatch-calibration-report/1", "ftx-bending-calibration-report/1", "ftx-friction-calibration-report/1"].includes(r.calibration?.schema)) {
    return measuredMechanicsResult(parent, r);
  }
  if (r.comparison) {
    const comparison = r.comparison, decision = comparison.fit_decision;
    const models = table(parent, "Recovery model comparison — FIT choice before held-out checks",
      ["Model", "Declared parameters", "FIT outcome", "FIT RMS", "FIT peak", "FIT equivalent", "Held-out outcome"]);
    for (const candidate of comparison.candidates) {
      const quality = candidate.calibration?.fit;
      cells(models, [candidate.id, metric(candidate.declared_parameters), candidate.fit_status,
        metric(quality?.rms_scaled), metric(quality?.peak_scaled),
        decision.equivalent_candidate_ids.includes(candidate.id) ? "Yes" : "No", candidate.check_status]);
    }
    const explanation = document.createElement("p");
    explanation.textContent = `Comparison outcome: ${comparison.status}. ` +
      `FIT-equivalent alternatives: ${decision.equivalent_candidate_ids.join(", ") || "none"}. ` +
      `Choice before held-out replay: ${decision.chosen_candidate_id || "unresolved"}. ` +
      "Fewer declared parameters is a reported preference and does not resolve equivalent spectra automatically. " +
      "A failed held-out check rejects the same chosen candidate; it never chooses another model. " +
      "Force scales and the RMS equivalence tolerance are not confidence intervals.";
    parent.append(explanation);
    detail(parent, "Alternative spectra, prediction differences, source observations and shared numerical work", comparison);
    if (!r.calibration) return { response: "Directional recovery model comparison", status: comparison.status,
      fit_decision: decision, objective_evaluations: comparison.objective_evaluations,
      projected_iterations: comparison.projected_iterations,
      next: decision.ambiguous ? "Review the FIT alternatives. An independently chosen model can be required in the form or named with select_candidate_id in a new request. It must still pass held-out checks." :
        "Review the candidate refusals and acquisition errors. This comparison has no material selection to assign." };
  }
  const c = r.calibration, nonlinear = c.schema === "ftx-nonlinear-swatch-calibration-report/1";
  const timeSearch = c.orthotropic_fit?.time_search;
  const method = (c.input.plastic_equilibrium ? "Fixed permanent stretch with " : "") +
    (nonlinear ? c.material?.membrane_response?.area_response ? "Nonlinear stretch, shear and area response" :
    "Nonlinear stretch and shear" : c.input.orthotropic ?
    timeSearch ? "Directional relaxation with times identified within declared bounds" : "Directional relaxation at the declared times" :
    "Proportional relaxation ratios and times");
  const t = table(parent, "Observed force errors — independent partitions", ["Partition", "Measured components", "Scaled RMS", "Scaled peak"]);
  for (const [name, quality] of [["Fit", c.fit], ["Held out", c.check]]) {
    cells(t, [quality ? name : `${name}: not supplied`, metric(quality?.components), metric(quality?.rms_scaled), metric(quality?.peak_scaled)]);
  }
  const range = nonlinear ? c.fitted_strain_range : c.input.strain_range;
  const domain = table(parent, nonlinear ? "Strain domain from fitting observations" : "Source-declared strain applicability",
    ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
  for (const [i, axis] of ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"].entries()) {
    cells(domain, [axis, metric(range?.[i]?.[0]), metric(range?.[i]?.[1])]);
  }
  if (nonlinear) areaCalibrationResult(parent, c);
  if (c.input.plastic_equilibrium) {
    const known = table(parent, "Known permanent-stretch branch at every acquisition node",
      ["Acquisition", "Partition", "Time (s)", "Permanent Green strain [warp, weft, shear]",
        "Accumulated permanent strain", "Known nominal force (N/m)", "Step loss (J/m²)", "Cumulative loss (J/m²)"]);
    for (const p of c.predictions || []) {
      const fixed = p.plastic_equilibrium;
      if (!fixed) continue;
      cells(known, [p.experiment, p.partition, metric(p.time_seconds), fixed.plastic_strain.map(metric).join(", "),
        fixed.accumulated_strain.map(metric).join(", "),
        fixed.nominal_n_m.map(row => row.map(metric).join(", ")).join(" / "),
        metric(fixed.step_dissipated_j_m2), metric(fixed.cumulative_dissipated_j_m2)]);
    }
    const scope = document.createElement("p");
    scope.textContent = "The permanent-stretch coefficients and their evidence are independently supplied and remain fixed. " +
      "Each acquisition starts at its declared pristine reference and advances the plastic state at every recorded node, including nodes without observed force. " +
      "Only the Maxwell recovery branches are identified. Their convolution integrates the declared piecewise-linear Green strain analytically; " +
      "the plastic response is a recorded-node return map, without a continuous-path or refinement claim. " +
      "FIT chooses recovery parameters before CHECK replay. The combined network requires its own source qualification.";
    parent.append(scope);
    detail(parent, "Fixed permanent-stretch observations and combined-network qualification", {
      plastic_equilibrium: c.input.plastic_equilibrium,
      material_id: c.input.material?.id,
      fixed_properties: c.input.material?.properties,
      sources: c.input.material?.sources,
      time_integration: r.time_integration });
  }
  if (c.orthotropic_fit) {
    const recovery = table(parent, timeSearch ? "Directional recovery — published stiffness at identified times" :
      "Directional recovery — published stiffness at supplied times", ["Time (s)", "Retained branch",
      "Warp / wale (N/m)", "Weft / course (N/m)", "Normal coupling (N/m)", "Shear (N/m)"]);
    for (const row of c.orthotropic_fit.candidates) {
      cells(recovery, [metric(row.time_seconds), row.active ? "Active" : "Inactive", ...row.stiffness_n_m.map(metric)]);
    }
    if (timeSearch) {
      const windows = table(parent, "Directional time search — declared windows and local sensitivity",
        ["Minimum time (s)", "Identified time (s)", "Maximum time (s)", "Time sensitivity", "Log-window boundary distance"]);
      for (const [i, row] of c.orthotropic_fit.candidates.entries()) {
        const bounds = c.input.orthotropic.time_bounds_seconds[i];
        cells(windows, [metric(bounds[0]), metric(row.time_seconds), metric(bounds[1]),
          metric(timeSearch.time_sensitivity[i]), metric(timeSearch.boundary_distance_fraction[i])]);
      }
      const diagnostics = table(parent, "Directional time search — local optimizer diagnostics", ["Diagnostic", "Value"]);
      for (const row of [
        ["Converged starts / attempted", `${metric(timeSearch.starts_converged)} / ${metric(timeSearch.starts_attempted)}`],
        ["Iterations in selected solve", metric(timeSearch.iterations)],
        ["Objective evaluations across starts and trials", metric(timeSearch.objective_evaluations)],
        ["Projected tensor iterations across all solves", metric(timeSearch.projected_iterations)],
        ["Maximum scaled gradient", metric(timeSearch.gradient_scaled_max)],
        ["Joint stiffness / time excitation pivot", metric(timeSearch.joint_excitation_pivot)]
      ]) cells(diagnostics, row);
      const interpretation = document.createElement("p");
      interpretation.textContent = "Times were identified within the request's declared windows. Boundary distance is a fraction of the log-time window: 0 is an endpoint and 0.5 is its center. " +
        "Time sensitivity is the scaled force response to log-time changes with fitted tensors held fixed. The gradient measures the remaining objective slope after fitting the tensors; the joint excitation pivot uses column-normalized fit data. " +
        "Review local convergence and excitation alongside the held-out errors; these diagnostics do not establish a global optimum, a unique spectrum or confidence intervals.";
      parent.append(interpretation);
    }
    const scope = document.createElement("p");
    scope.textContent = (timeSearch ?
      "Every identified time must retain an observable recovery branch; individual directional coefficients may still be zero. " :
      "Candidate times are supplied by the request, not optimized from the histories. Inactive candidates remain visible; an entirely inactive spectrum retains only the supplied equilibrium. ") +
      "The table shows the published tensors after any explicit zero threshold. " +
      "The source-declared strain domain is not inferred from small residuals.";
    parent.append(scope);
    detail(parent, "Unconstrained, physically constrained and published candidate tensors (display only)", c.orthotropic_fit);
  }
  const integration = !nonlinear ? c.material?.membrane_relaxation?.integration : null;
  if (integration && integration !== "backward_euler") {
    const scheme = document.createElement("p");
    scheme.textContent = `Time integration scheme: ${integration}.` +
      (typeof r.time_integration === "string" && r.time_integration ? ` ${r.time_integration}` : "");
    parent.append(scheme);
  }
  const note = document.createElement("p");
  note.textContent = "Scaled errors use the input's declared force scales; they are not confidence intervals. " +
    "An absent held-out partition is not a passed check. Fitted coefficients remain estimates, and coefficient availability does not establish a successful garment simulation or measured fit.";
  parent.append(note);
  if (!nonlinear) detail(parent, "Identified recovery branches and initial-state declaration (display only)",
    c.material.membrane_relaxation || { response: "Supplied equilibrium only; no active recovery branches." });
  detail(parent, "Complete observations, predictions, residuals and identification diagnostics (display only)", c);
  return { response: method, material_id: r.selection.id, allow_estimates: r.selection.allow_estimates,
    ...(integration && integration !== "backward_euler" ? { integration } : {}),
    mechanical_coefficients_available: r.material.capabilities.mechanical_coefficients?.ready === true,
    mechanics_refusal: r.material.capabilities.mechanical_coefficients?.refusal,
    missing_mechanics: c.missing_mechanics, input_sha256: c.input_sha256,
    error_budgets: { max_rms_scaled: c.input.max_rms_scaled, max_peak_scaled: c.input.max_peak_scaled },
    next: "Review capabilities, then assign the identified selection above and bind the pattern." };
}
function stripHistoryResult(parent, r) {
  const note = document.createElement("p");
  note.textContent = "The prescribed grips load, hold and unload one material specimen. Accepted material history " +
    "persists throughout the program. Stored energy, free-vertex motion and dissipated work remain separate; " +
    "these values do not establish total actuator work, out-of-plane buckling or measured garment behavior.";
  parent.append(note);
  const parallel = r.input?.material?.record?.membrane_relaxation?.parallel_plasticity;
  if (parallel?.model === "parallel_green_maxwell_plastic/1") {
    const network = document.createElement("p");
    network.textContent = "Declared parallel network: the equilibrium branch retains permanent strain, while Maxwell branches retain their own viscous strains. " +
      "Plastic flow uses equilibrium-branch stress; Maxwell arms share the total material strain. " +
      "The report keeps plastic and Maxwell dissipation separate. Matched specimen and garment validation remain independent requirements.";
    parent.append(network);
    detail(parent, "Declared permanent-set and recovery network", {
      declaration: parallel, material_sha256: r.input.material.expected_sha256, model_scope: r.model_scope });
  }
  const relaxationIntegration = r.states.find((s) => s.relaxation?.integration)?.relaxation?.integration
    || r.input?.material?.record?.membrane_relaxation?.integration;
  if (relaxationIntegration && relaxationIntegration !== "backward_euler") {
    const scheme = document.createElement("p");
    scheme.textContent = `Maxwell relaxation integration: ${relaxationIntegration}` +
      (relaxationIntegration === "exact_exponential" ? " (step-size-invariant exact piecewise-linear Prony branches)." : ".");
    parent.append(scheme);
  }
  const hasDamage = r.states.some((s) => typeof s.damage_dissipation_j === "number")
    || r.input?.material?.record?.structure?.membrane_damage_model === "isotropic_accumulated_damage/1";
  if (hasDamage) {
    const damageNote = document.createElement("p");
    damageNote.textContent = "Opt-in isotropic membrane stiffness degradation (isotropic_accumulated_damage/1): " +
      "accepted-step scalar degradation keeps plastic and damage dissipation separate and excludes rupture, localization or garment fit.";
    parent.append(damageNote);
  }
  const columns = ["Time (s)", "Grip extension fraction",
    "Moving-grip force (N)", "Mid-gauge width (m)", "Dynamic residual (N)", "Stored energy (J)",
    "Free kinetic energy (J)", "Maxwell dissipation (J)", "Plastic dissipation (J)"];
  if (hasDamage) columns.push("Damage dissipation (J)");
  const states = table(parent, "Loading and recovery history", columns);
  for (const state of r.states) {
    const row = [state.time_s, state.extension_fraction, state.force_n,
      state.mid_width_m, state.free_dynamic_residual_n, state.stored_membrane_energy_j,
      state.free_kinetic_energy_j, state.maxwell_dissipation_j, state.plastic_dissipation_j];
    if (hasDamage) row.push(state.damage_dissipation_j);
    cells(states, row.map(metric));
  }
  detail(parent, "Frozen material, fixture and complete loading program", r.input);
  return { schema: r.schema, input_sha256: r.input_sha256, steps: r.states.length,
    ...(relaxationIntegration && relaxationIntegration !== "backward_euler" ? { relaxation_integration: relaxationIntegration } : {}),
    model_scope: r.model_scope,
    next: "Download the original request, complete report and exact frozen replay below." };
}
function cylinderExperimentResult(parent, r) {
  const note = document.createElement("p");
  note.textContent = "A source-qualified fabric specimen wraps around rigid cylindrical holders with explicit pretension offset, " +
    "tare subtraction and timestamped twist, compression or stretch-slip waypoints. Forward cylinder simulation audits protocol " +
    "discrepancies and never promotes uncalibrated specimens to garment mechanics readiness.";
  parent.append(note);
  const waypointGeometry = r.input?.geometry_output === "waypoints";
  const snapshotCount = waypointGeometry ? r.states.filter((state) => state.positions_m?.length).length : 0;
  if (waypointGeometry) {
    const snapshots = document.createElement("p");
    snapshots.textContent = `Mesh snapshots at ${snapshotCount} loading waypoints. Reactions and energy cover all ${r.states.length} reported states.`;
    parent.append(snapshots);
  }
  if (r.protocol_audit?.discrepancies?.length) {
    const warn = document.createElement("p");
    warn.textContent = `Protocol discrepancies (${r.protocol_audit.discrepancies.length}): ${r.protocol_audit.discrepancies.join("; ")}`;
    parent.append(warn);
  }
  const relaxationIntegration = r.states.find((s) => s.relaxation?.integration)?.relaxation?.integration
    || r.input?.material?.record?.membrane_relaxation?.integration;
  if (relaxationIntegration && relaxationIntegration !== "backward_euler") {
    const scheme = document.createElement("p");
    scheme.textContent = `Maxwell relaxation integration: ${relaxationIntegration}` +
      (relaxationIntegration === "exact_exponential" ? " (step-size-invariant exact piecewise-linear Prony branches)." : ".");
    parent.append(scheme);
  }
  const hasDamage = r.states.some((s) => typeof s.membrane_damage_dissipation_j === "number")
    || r.input?.material?.record?.structure?.membrane_damage_model === "isotropic_accumulated_damage/1";
  if (hasDamage) {
    const damageNote = document.createElement("p");
    damageNote.textContent = "Opt-in isotropic membrane stiffness degradation (isotropic_accumulated_damage/1): " +
      "accepted-step scalar degradation keeps membrane plastic and damage dissipation separate and excludes rupture, localization or garment fit.";
    parent.append(damageNote);
  }
  const columns = ["Time (s)", "Axial travel (m)",
    "True axial ext.", "Twist (deg)", "Tare force (N)", "Tare torque (N·m)", "Mean mid-radius (m)",
    "Momentum residual (N)", "Stored membrane (J)", "Stored bending (J)"];
  if (hasDamage) columns.push("Membrane plastic (J)", "Membrane damage (J)");
  if (waypointGeometry) columns.push("Mesh snapshot");
  const states = table(parent, "Cylindrical-holder reactions and energy history", columns);
  for (const state of r.states) {
    const row = [state.time_s, state.axial_displacement_m, state.true_axial_extension_fraction,
      state.rotation_deg, state.tare_adjusted_force_n, state.tare_adjusted_torque_nm, state.mid_radius_range_m?.[2],
      state.momentum_balance_residual_n, state.stored_membrane_energy_j, state.stored_bending_energy_j];
    if (hasDamage) row.push(state.membrane_plastic_dissipation_j, state.membrane_damage_dissipation_j);
    const formatted = row.map(metric);
    if (waypointGeometry) formatted.push(state.positions_m?.length ? "Available" : "");
    cells(states, formatted);
  }
  detail(parent, "Protocol audit, pretension and timestamp rates", r.protocol_audit);
  detail(parent, "Frozen material, cylindrical holder and loading program", r.input);
  return { schema: r.schema, input_sha256: r.input_sha256, steps: r.states.length,
    ...(relaxationIntegration && relaxationIntegration !== "backward_euler" ? { relaxation_integration: relaxationIntegration } : {}),
    ...(waypointGeometry ? { mesh_snapshots: snapshotCount } : {}),
    active_gauge_mass_kg: r.active_gauge_mass_kg, newton_iterations: r.newton_iterations,
    discrepancy_count: r.protocol_audit?.discrepancies?.length ?? 0,
    mechanics_readiness_promoted: r.mechanics_readiness_promoted, model_scope: r.model_scope,
    next: "Download the original request, complete report and exact frozen replay below." };
}
function cylinderCalibrationResult(parent, r) {
  const c = r.calibration;
  const fixedPlasticity = c.schema === "ftx-cylinder-calibration-report/3";
  const identifiedPlasticity = c.schema === "ftx-cylinder-calibration-report/4";
  const jointHistory = c.schema === "ftx-cylinder-calibration-report/5";
  const panelBending = c.schema === "ftx-cylinder-calibration-report/6";
  const parallel = fixedPlasticity || identifiedPlasticity || jointHistory;
  const history = parallel || c.schema === "ftx-cylinder-calibration-report/2";
  const errors = table(parent, "Observed cylindrical-holder channel errors — independent partitions",
    ["Partition", "Measured components", "Scaled RMS", "Scaled peak"]);
  for (const [name, quality] of [["Fit", c.fit], ["Held out", c.check]]) {
    cells(errors, [quality ? name : `${name}: not supplied`, metric(quality?.components),
      metric(quality?.rms_scaled), metric(quality?.peak_scaled)]);
  }
  const params = table(parent, jointHistory ? "Jointly identified permanent stretch and Maxwell recovery" :
    panelBending ? "Identified directional panel-bending coefficients" :
    identifiedPlasticity ? "Identified directional yield and hardening" :
    history ? "Identified canonical shell and Maxwell branch parameters" : "Identified canonical shell parameters",
    ["Property", ...(history && !identifiedPlasticity ? ["Maxwell branch"] : []), "Unit", "Lower bound", "Candidate value", "Upper bound"]);
  for (const [i, d] of (c.parameter_descriptors || []).entries()) {
    cells(params, [d.key, ...(history && !identifiedPlasticity ? [d.branch_id ?? "Not applicable"] : []),
      d.unit, metric(d.bounds?.[0]), metric(c.parameters?.[i]), metric(d.bounds?.[1])]);
  }
  const domain = table(parent, "Observed material Green-strain range in FIT cylindrical fields",
    ["Material direction", "Minimum Green strain", "Maximum Green strain"]);
  for (const [i, axis] of ["Warp / wale (E11)", "Weft / course (E22)", "Engineering shear (2 E12)"].entries()) {
    cells(domain, [axis, ...(c.fitted_green_strain_range?.[i] || []).map(metric)]);
  }
  const work = table(parent, "Inverse solve, excitation and mesh diagnostics", ["Diagnostic", "Value"]);
  for (const row of [
    ["Identification outcome", c.accepted ? "ACCEPTED" : "NOT ACCEPTED"],
    ["Stationary / attempted starts", `${c.starts.filter(s => s.converged).length} / ${c.starts.length}`],
    ["Normalized excitation pivot", metric(c.excitation_pivot)],
    ["Forward solves / limit", `${metric(c.forward_solves)} / ${metric(c.input.policy.max_forward_solves)}`],
    ...(c.input?.policy?.sensitivity === "adjoint" ? [["Sensitivity method", "Adjoint (implicit function theorem)"]] : []),
    ...(c.adjoint_solves > 0 ? [["Adjoint linear solves", metric(c.adjoint_solves)]] : []),
    ["Doubled-mesh change / limit", `${metric(c.mesh_change_peak_scaled)} / ${metric(c.input.policy.max_mesh_scaled)}`],
    ["Enforced-domain replay", c.domain_replay_verified ? "Verified" : "Not verified"],
    ["Garment mechanics ready", r.simulation_ready === true ? "Yes" : "No"]
  ]) cells(work, row);
  if (c.search_recovery) for (const row of [
    ["Refused exploratory solves", metric(c.search_recovery.refused_forward_solves)],
    ["Sensitivity interval halvings", metric(c.search_recovery.sensitivity_halvings)],
    ["One-sided sensitivity columns", metric(c.search_recovery.one_sided_sensitivity_columns)]
  ]) cells(work, row);
  if (c.temporal_refinement) {
    const refinement = c.temporal_refinement;
    const time = table(parent, "Doubled temporal subdivisions at the fixed candidate", ["Diagnostic", "Value"]);
    for (const row of [
      ["Substeps per original step", metric(refinement.subdivision_factor)],
      ["Original / refined step upper bounds (s)", `${metric(refinement.max_step_s)} / ${metric(refinement.refined_max_step_s)}`],
      ["Scaled temporal change / limit", `${metric(refinement.peak_scaled)} / ${metric(c.input.policy.max_time_scaled)}`],
      ["Temporal refinement", refinement.accepted ? "ACCEPTED" : "NOT ACCEPTED"]
    ]) cells(time, row);
  }
  const predictions = table(parent, "Doubled-mesh cylindrical predictions and signed channel residuals",
    ["Experiment / observation", "Partition", "Waypoint", "Tare force (N)", "Force residual (N)",
      "Tare torque (N·m)", "Torque residual (N·m)", "Mean mid-radius (m)", "Mid-radius residual (m)"]);
  for (const p of c.predictions || []) {
    cells(predictions, [`${p.experiment} / ${p.observation}`, p.partition, metric(p.waypoint_index),
      metric(p.state?.tare_adjusted_force_n), p.force_residual_n == null ? "Not observed" : metric(p.force_residual_n),
      metric(p.state?.tare_adjusted_torque_nm), p.torque_residual_nm == null ? "Not observed" : metric(p.torque_residual_nm),
      metric(p.state?.mid_radius_range_m?.[2]), p.mean_mid_radius_residual_m == null ? "Not observed" : metric(p.mean_mid_radius_residual_m)]);
  }
  if (parallel) {
    const energy = table(parent, jointHistory ? "Jointly identified permanent stretch and separate recovery losses" :
      identifiedPlasticity ? "Identified permanent stretch and separate recovery losses" : "Preserved permanent stretch and separate recovery losses",
      ["Experiment / observation", "Stored membrane energy (J)", "Maxwell dissipation (J)", "Permanent-stretch dissipation (J)"]);
    for (const p of c.predictions || []) {
      cells(energy, [`${p.experiment} / ${p.observation}`, metric(p.state?.stored_membrane_energy_j),
        metric(p.state?.maxwell_dissipation_j), metric(p.state?.membrane_plastic_dissipation_j)]);
    }
  }
  if (c.reasons?.length) {
    const reasons = document.createElement("p"); reasons.textContent = c.reasons.join(" "); parent.append(reasons);
  }
  const note = document.createElement("p");
  note.textContent = "Each prediction solves the 3D wrapped cylindrical shell with isometric polygon chord radius, " +
    "explicit pretension offset, tare subtraction and prescribed axial/twist holder trajectories. " +
    (panelBending ? "Selected directional panel-bending coefficients use the original bending model and preferred curvature. " +
      "The complete declared stiffness box remains positive definite, and unselected bending observations and scalar seam rigidity stay fixed. " +
      "Finite-difference identification retains independent FIT/CHECK and mesh-refinement gates; no curvature validity range is inferred. " : "") +
    (history ? (jointHistory ? "Selected permanent-set and Maxwell recovery coefficients are jointly identified from the complete cyclic holder history. The elastic tensor, network qualification and all unselected observations remain unchanged. Both families share one source receipt and the same FIT-only support. Plastic and Maxwell dissipation remain separate; neither is automatically converted to heat. " :
      identifiedPlasticity ? "The independently qualified generalized-Maxwell recovery law remains fixed. " : "Rate-dependent coefficients retain the explicitly supplied generalized-Maxwell branches. ") +
      (identifiedPlasticity ? "Only the selected directional yield and hardening coefficients are identified from the complete cyclic holder history. Unselected plastic observations, the equilibrium tensor and recovery sources remain unchanged. " +
        "Plastic and Maxwell dissipation remain separate; neither is automatically converted to heat. " : "") +
      (fixedPlasticity ? "Only the selected Maxwell recovery coefficients are identified. The independently qualified permanent-stretch law, equilibrium tensor and their sources stay fixed through every load, unload and hold. " +
        "Plastic and Maxwell dissipation remain separate; neither is automatically converted to heat. " : "") +
      "Temporal checks use two substeps for every original step on the doubled spatial mesh. " +
      "Pressure-specific reported_thickness remains separate from unloaded contact thickness; " +
      (identifiedPlasticity || jointHistory ? "unselected plastic properties, body friction and clamp-slip mechanics remain uninferred." :
        "additional plasticity, body friction and clamp-slip mechanics remain uninferred.") :
      "Pressure-specific reported_thickness is never promoted to unloaded contact thickness, and missing body friction, " +
      "rate dependence, hysteresis or unmodeled clamp slip remain uninferred.");
  parent.append(note);
  detail(parent, "Complete cylindrical calibration decision, starts, protocol audits and residuals", c);
  return { response: "3D cylindrical-holder shell", status: c.accepted ? "ACCEPTED" : "NOT ACCEPTED",
    held_out: c.check ? "Evaluated; inspect independent residuals and acceptance reasons" : "Not supplied",
    input_sha256: c.input_sha256, material_id: r.selection?.id,
    allow_estimates: r.selection?.allow_estimates,
    ...(fixedPlasticity ? { permanent_stretch_law: "Preserved; not identified" } : {}),
    ...(identifiedPlasticity ? { permanent_stretch_law: "Selected yield and hardening identified", recovery_law: "Preserved; not identified" } : {}),
    ...(jointHistory ? { permanent_stretch_law: "Jointly identified selected yield and hardening", recovery_law: "Jointly identified selected Maxwell coefficients" } : {}),
    ...(panelBending ? { panel_bending: "Selected directional stiffnesses identified; kinematics and preferred curvature preserved" } : {}),
    ...(c.input?.policy?.sensitivity === "adjoint" ? { sensitivity: "adjoint" } : {}),
    ...(c.adjoint_solves > 0 ? { adjoint_solves: c.adjoint_solves } : {}),
    ...(c.temporal_refinement ? { temporal_refinement: c.temporal_refinement } : {}),
    simulation_ready: r.simulation_ready === true,
    mechanical_coefficients_available: r.material?.capabilities.mechanical_coefficients?.ready === true,
    mechanics_refusal: r.mechanics_refusal || r.material?.capabilities.mechanical_coefficients?.refusal,
    next: r.selection ? "Review capabilities and missing contact properties, then assign the identified selection and bind the pattern." :
      "Review the retained acquisition, excitation and check diagnostics. No identified selection is available to assign." };
}
function stripResult(parent, op, r) {
  if (op === "stripAcquisition") {
    const curves = table(parent, "Original complete force acquisitions", ["Specimen", "Cut direction", "Original rows", "Archive entry", "Source SHA-256"]);
    for (const curve of r.curves) {
      cells(curves, [curve.specimen, curve.direction, metric(curve.observations.length), curve.entry, curve.sha256]);
      detail(parent, `${curve.specimen} / ${curve.direction}: original loading and unloading observations`, curve);
    }
    if (r.transverse_curves?.length) {
      const transverse = table(parent, "Original transverse acquisitions", ["Specimen", "Cut direction", "Original rows", "Archive entry", "Source SHA-256"]);
      for (const curve of r.transverse_curves) {
        cells(transverse, [curve.specimen, curve.direction, metric(curve.observations.length), curve.entry, curve.sha256]);
        detail(parent, `${curve.specimen} / ${curve.direction}: original transverse observations and measurement scope`, curve);
      }
      const note = document.createElement("p");
      note.textContent = "Transverse compression fractions retain the original source channels. Exact spatial sampling and loading/unloading tags are not reported; equivalence to the solver's mid-gauge width is unverified. These values are not converted to widths, local strains or Poisson ratios.";
      parent.append(note);
    }
    if (r.transverse_readme) detail(parent, "Original acquisition README, source identity and fractional units", r.transverse_readme);
    detail(parent, "Source protocol, declared conditions and unverified model assumptions", r.protocol);
    detail(parent, "Original specimen metadata and license", { metadata_json: r.metadata_json, license: r.license });
    return { acquisition_sha256: r.acquisition_sha256, archive_url: r.archive_url, retrieved_on: r.retrieved_on,
      free_gauge_length_m: r.protocol.free_gauge_length_m, reference_width_m: r.protocol.reference_width_m,
      next: "Review the complete source curves and protocol before authoring a separate experiment or calibration request. Grip extension does not establish local membrane strain or transverse deformation." };
  }
  if (op === "stripExperiment") {
    const states = table(parent, "Production-solver grip reactions", ["Grip extension fraction", "Moving-grip force (N)",
      "Fixed-grip force (N)", "Free-force residual (N)", "Grip imbalance (N)", "Mid-gauge width (m)", "Strain energy (J)"]);
    for (const state of r.states) cells(states, [state.extension_fraction, state.force_n, state.fixed_grip_force_n,
      state.free_force_residual_n, state.grip_balance_residual_n, state.mid_width_m, state.energy_j].map(metric));
    detail(parent, "Frozen request, nonuniform element strains and equilibrium positions", r);
    return { input_sha256: r.input_sha256, fixture: r.input.fixture, controls: r.input.controls, model_scope: r.model_scope };
  }
  return stripCalibrationResult(parent, r);
}
function show(op, msg, request) {
  const r = msg.result;
  if (op === "catalog") {
    $("catalog").replaceChildren();
    for (const record of r.materials) {
      const option = document.createElement("option"); option.value = record.id;
      option.textContent = `${record.name} · ${record.form} · ${record.property_count} scalar properties`;
      $("catalog").append(option);
    }
  } else if (op === "inspect") {
    preparedBy = null; inspectResult(r);
  } else if (op === "garmentcode") {
    preparedImport = { pattern_json: r.pattern_json, fit_spec_json: r.fit_spec_json,
      source_sha256: r.report.source_sha256, annotations_sha256: r.report.annotations_sha256 };
    $("useGarmentcodeFit").checked = false;
    const report = r.report, s = sections.get(op); s.section.hidden = false;
    s.summary.textContent = text({ status: report.status, scope: report.scope,
      source_units_per_meter: report.source_units_per_meter, counts: report.counts,
      source_sha256: report.source_sha256, annotations_sha256: report.annotations_sha256,
      circular_arc_approximations: report.circular_arcs?.curves.length,
      missing_semantics: report.missing_semantics, limitations: report.limitations });
    const note = document.createElement("p");
    note.textContent = "REVIEW_REQUIRED: conversion preserves supported evaluated geometry; it does not establish garment completeness or fit. " +
      "Review the missing construction information. Check panels opens a separate flat check. Use imported pattern replaces the current workbench pattern. " +
      (r.fit_spec_json ? "You can also select the supplied fit specification when adopting this pattern, or keep your own choice." : "No fit specification was supplied.");
    s.comparison.append(note);
    const panels = table(s.comparison, "Original panels and native physical pieces", ["Source panel", "Native piece", "Winding reversed"]);
    for (const panel of report.panels) cells(panels, [panel.source_panel, panel.piece, panel.winding_reversed ? "Yes" : "No"]);
    if (report.circular_arcs) {
      const arcs = report.circular_arcs, explanation = document.createElement("p");
      explanation.textContent = "Circular edges are imported as polylines under your explicit limits. " + arcs.scope;
      s.comparison.append(explanation);
      const t = table(s.comparison, "Circular-arc approximation: admitted bound / requested limit", [
        "Source panel / edge", "Native edge", "Radius (mm)", "Source arc", "Segments",
        "Distance bound / limit (mm)", "Length error bound / limit (mm)", "Polyline / circular length (mm)",
      ]);
      for (const arc of arcs.curves) cells(t, [
        `${arc.source_panel} / ${arc.source_edge}`, `${arc.piece}/${arc.edge}`, metric(arc.radius_mm),
        `${arc.large_arc ? "Major" : "Minor"}; ${arc.right ? "right" : "left"}`, metric(arc.segments),
        `${metric(arc.max_deviation_bound_mm)} / ${metric(arcs.policy.max_sagitta_mm)}`,
        `${metric(arc.length_error_bound_mm)} / ${metric(arcs.policy.max_length_error_mm)}`,
        `${metric(arc.polyline_length_mm)} / ${metric(arc.arc_length_mm)}`,
      ]);
    }
    detail(s.comparison, "Complete panel, edge, stitch, geometry and source review", report);
    for (const f of msg.files) link(op, s.links, f);
  } else if (op === "outfit") {
    outfit = { request_json: r.request_json, composition_json: r.composition_json };
    installPattern(r.pattern_json, `${r.composition.garments.length} garments in one composed outfit`, r.composition.garments);
    $("selfContact").checked = true;
    const s = sections.get(op); s.section.hidden = false;
    s.summary.textContent = text({ request_sha256: r.request_sha256,
      composed_pattern_sha256: r.composition.composed_pattern_sha256,
      garments: r.composition.garments.map(g => ({ id: g.id, pieces: g.pieces, attached_mass: g.attached_mass })),
      scope: r.scope });
    detail(s.comparison, "Original garment, piece, seam and accessory correspondence", r.composition);
    for (const f of msg.files) link(op, s.links, f);
  } else if (op === "bind") {
    bound = r;
    const pre = document.createElement("pre"); pre.textContent = text({ pattern_sha256: r.pattern_sha256, geometry_changed: r.geometry_changed,
      pieces: r.pieces, elastic_casings: r.frozen_elastic_casings,
      material_resolution: { without_self_contact: r.drape_materials_without_self_contact, with_self_contact: r.drape_materials_with_self_contact } });
    $("boundSummary").replaceChildren();
    boundContacts($("boundSummary"), r);
    $("boundSummary").append(pre);
    for (const f of msg.files) link(op, $("bindFiles"), f);
  } else if (op === "elasticTargets") {
    const selected = new Set(Array.from($("elasticInstances").selectedOptions, option => option.value));
    elasticTargetIds = r.targets.map(target => target.instance);
    $("elasticInstances").replaceChildren();
    for (const instance of elasticTargetIds) {
      const option = document.createElement("option"); option.value = instance; option.textContent = instance;
      option.selected = selected.has(instance); $("elasticInstances").append(option);
    }
    $("elasticSummary").textContent = elasticTargetIds.length ?
      `${elasticTargetIds.length} authored physical casing instance(s). Select casings and stage an inspected finished band.` :
      "This pattern has no authored physical elastic casings. Author the casing geometry and relaxed lengths in the pattern before substituting bands.";
  } else if (op === "stageElastic") {
    elasticChange = r.elastic_casings_json;
    edits(); clear(["bind", ...boundOperations]);
    $("elasticSummary").textContent = `Staged frozen bands for ${Object.keys(JSON.parse(elasticChange)).length} physical casing instance(s). Save this configuration to compare, or freeze selections & bind to apply.`;
  } else if (op === "stageInterface") {
    ++interfaceRead; interfaceChange = r.interfaces_json; interfaceReady = true;
    $("interfacesFile").value = "";
    $("replaceCalibratedInterface").checked = false;
    edits(); clear(["bind", ...boundOperations]);
    clear(["stagedInterfaces"]);
    link("stagedInterfaces", $("stagedInterfaceFiles"), {
      name:"staged-interfaces.json", text:interfaceChange, mime:"application/json"
    });
    $("interfacesSummary").textContent = `Staged calibrated pair in ${JSON.parse(r.interfaces_json).length} retained contact pair(s). Freeze selections & bind to apply.`;
  } else {
    const pairCalibration = op === "calibrate" && r.binding?.kind === "interface";
    if (op === "benchKit") setBenchGeneratedTemplates(msg.files, r.layout);
    if (op === "treatment") preparedTreatment = typeof r.pattern_json === "string" ? r.pattern_json : null;
    if (pairCalibration || (op === "benchIngest" && r.benchInterface)) {
      calibratedPair = {origin:op, json:pairCalibration ? r.interface_json : r.benchInterface};
      const pair = JSON.parse(calibratedPair.json);
      $("replaceCalibratedInterface").checked = false;
      const label = pairCalibration ? "Calibrated pair" : r.report.synthetic_lab_only ? "Synthetic bench pair" : "Bench pair";
      $("calibratedInterfaceSummary").textContent = `${label}: ${pair.materials.join(" / ")}. Stage this pair after assigning those exact materials.` +
        (pairCalibration ? "" : pair.allow_estimates ? " Pair estimate admitted." : " Pair estimate disabled for contact.");
    }
    if (op === "pressure" || op === "linearizeOrigin" || (op === "calibrate" && !pairCalibration) || op === "stripFit" || op === "cylinderFit" || op === "benchIngest") {
      invalidateThermalSelection();
      ++selectionRead; preparedBy = op;
      if (typeof r.selection_json === "string" && (!["stripFit", "cylinderFit"].includes(op) || r.calibration?.accepted === true)) {
        $("selection").value = r.selection_json;
        inspectResult(["pressure", "linearizeOrigin"].includes(op) ? r.inspection : r.material, r.selection_json);
      } else {
        $("selection").value = "";
        inspected = null;
        $("detail").textContent = "";
        $("capabilities").replaceChildren();
      }
    }
    const s = sections.get(op); s.section.hidden = false;
    if (op === "pressure" && r.schema === "ftx-material-compression-report/1") pressureResult(r, msg.files);
    if (op === "benchIngest" && r.benchInterface) {
      const next = document.createElement("a");
      next.href = "#calibratedInterfaceSummary";
      next.textContent = "Assign the two exact sheets and stage their contact pair";
      s.comparison.append(next);
    }
    if (request.exchange) exchangeSourceNote(s.comparison, request.exchange);
    if (exchangeOps.includes(op)) exchangeMap(s.comparison, op, r);
    if (op === "cut" || op === "stock") {
      knifeProgramResult(s.comparison, r.program, op === "stock" ? "Finite-stock plan" : "Cutting plan", r.program_refusal);
    }
    if (op === "fold") nappyOccupancyResult(s.comparison, r.body?.nappy_occupancy);
    if (op === "microclimate") microclimateResult(s.comparison, r);
    if (op === "lowerVisco") lowerViscoResult(s.comparison, r);
    if (op === "cutJob") cuttingJobComparison(op, s.comparison,
      [{ key: "Current bound pattern", cutting_job: { status: "available", result: r } }], false);
    if (request.coupon) couponResult(op, s, request, msg);
    const foldElasticHold = op === "fold" ? elasticHoldWindowSummary(r) : null;
    const storage = op === "thermalSteady" ? stackHeatStorage(r.request.layers, msg.inspectedLayers) : null;
    const summary = ["screen", "study", "scenario"].includes(op) ? comparison(op, r) :
      op === "benchKit" && Array.isArray(r.swatches) ? benchKitResult(s, r, msg.files) :
      op === "benchCheckDesign" && Array.isArray(r.recommended_additions) ? benchDesignResult(s.comparison, r) :
      op === "benchIngest" && r.report?.diagnostics ? benchIngestResult(s.comparison, r.report) :
      op === "benchTrio" ? benchTrioResult(r) :
      op === "bodyCheck" ? bodyCheckResult(s.comparison, r) :
      op === "linearizeOrigin" ? originResult(s.comparison, r) :
      op === "calibrate" ? calibrationResult(s.comparison, r) :
      op === "stripHistory" ? stripHistoryResult(s.comparison, r) :
      op === "cylinderExperiment" ? cylinderExperimentResult(s.comparison, r) :
      op === "cylinderFit" ? cylinderCalibrationResult(s.comparison, r) :
      ["stripAcquisition", "stripExperiment", "stripFit"].includes(op) ? stripResult(s.comparison, op, r) :
      op === "fold" ? { settled: r.settled, flags: r.flags, material: r.material?.basis,
        legs: r.body?.legs || "standing", leg_fraction: r.body?.leg_fraction ?? 1,
        ...(r.body?.hip_abduction_deg ? { hip_abduction_deg: r.body.hip_abduction_deg } : {}),
        ...(r.body?.skinning ? { skinning: r.body.skinning } : {}),
        ...(r.hand_collider ? { hand_collider: r.hand_collider } : {}),
        ...(r.foot_collider ? { foot_collider: r.foot_collider } : {}),
        ...(r.hand_pose ? { hand_pose: r.hand_pose } : {}),
        ...(r.arm_pose || r.body?.arm_pose ? { arm_pose: r.arm_pose ?? r.body.arm_pose } : {}),
        ...(r.body?.thumb_pose ? { thumb_pose: r.body.thumb_pose } : {}),
        ...(r.body?.authored_hand_surface_pairs_tested !== undefined ? { authored_hand_surface_pairs_tested: r.body.authored_hand_surface_pairs_tested } : {}),
        ...(r.numerical?.newton_strategy ? { newton_strategy: r.numerical.newton_strategy } : {}),
        ...(r.numerical?.nedo ? { nedo: r.numerical.nedo } : {}),
        ...(r.numerical?.integrator ? { integrator: r.numerical.integrator } : {}),
        ...(r.numerical?.bending_model && r.numerical.bending_model !== "quadratic" ? { bending_model: r.numerical.bending_model } : {}),
        ...(r.numerical?.compression_model && r.numerical.compression_model !== "axis_aligned" ? { compression_model: r.numerical.compression_model } : {}),
        ...(r.numerical?.damping ? { damping: r.numerical.damping } : {}),
        ...(r.numerical?.adaptive_barrier ? { adaptive_barrier: r.numerical.adaptive_barrier } : {}),
        ...(r.numerical?.stick_slip ? { stick_slip: r.numerical.stick_slip } : {}),
        ...(r.numerical?.self_stick_slip ? { self_stick_slip: r.numerical.self_stick_slip } : {}),
        ...(r.numerical?.mesh ? { mesh: r.numerical.mesh } : {}),
        ...(r.numerical?.construction ? { construction: r.numerical.construction } : {}),
        ...(r.numerical?.start_self_repulsion ? { start_self_repulsion: r.numerical.start_self_repulsion } : {}),
        ...(r.numerical?.authored_crease_hinges > 0 ? { authored_crease_hinges: r.numerical.authored_crease_hinges } : {}),
        settling: r.numerical?.settling,
        ...(r.numerical?.time_subdivision ? { time_subdivision: r.numerical.time_subdivision } : {}),
        ...(r.start_repair ? { start_repair: r.start_repair } : {}),
        ...(foldElasticHold ? { elastic_hold_window: foldElasticHold } : {}),
        ...(r.static_equilibrium ? { static_equilibrium: {
          status: r.static_equilibrium.status,
          ...(r.static_equilibrium.result ? {
            max_displacement_m: r.static_equilibrium.result.max_displacement_m,
            rms_displacement_m: r.static_equilibrium.result.rms_displacement_m,
            iterations: r.static_equilibrium.result.solve?.iterations,
          } : {}),
          ...(r.static_equilibrium.refusal ? { refusal: r.static_equilibrium.refusal } : {}),
        } } : {}),
        ...(typeof r.bending_history?.model === "string" && r.bending_history.model ? { bending_plasticity: {
          model: r.bending_history.model,
          ...(Number.isFinite(r.bending_history.plastic_dissipation_j)
            ? { plastic_dissipation_j: r.bending_history.plastic_dissipation_j } : {}),
        } } : {}),
        ...(typeof r.membrane_plasticity_history?.model === "string" && r.membrane_plasticity_history.model ? { membrane_plasticity: {
          model: r.membrane_plasticity_history.model,
          ...(Number.isFinite(r.membrane_plasticity_history.plastic_dissipation_j)
            ? { plastic_dissipation_j: r.membrane_plasticity_history.plastic_dissipation_j } : {}),
        } } : {}),
        ...(r.membrane_plasticity_history?.damage_model ? { membrane_damage: {
          model: r.membrane_plasticity_history.damage_model,
          damage_dissipation_j: r.membrane_plasticity_history.damage_dissipation_j,
        } } : {}),
        ...(r.membrane_history?.integration && r.membrane_history.integration !== "backward_euler"
          ? { relaxation_integration: r.membrane_history.integration } : {}),
        body_source: r.body?.shape_source || "Tape-fitted MODEL_FIT shape", body_fit: r.body?.fit,
        measurement_comparison: r.body?.measurement_comparison } :
      op === "cut" ? { pattern_sha256: r.pattern_sha256, maximum_marker_length_m: r.options?.maximum_marker_length_m,
        ...(r.marker_consolidation ? { marker_consolidation: r.marker_consolidation } : {}),
        rolls: r.rolls.map((x, i) => ({ marker_number: i + 1, material: x.material?.authored?.id,
        width_m: x.width_m, ...(x.layout_width ? { layout_width: x.layout_width } : {}),
        length_m: x.length_m, stock_mass_kg: x.stock_mass_kg, utilization: x.utilization })), limitations: r.limitations } :
      op === "price" ? procurementResult(s.comparison, r) :
      op === "stockIdentities" ? stockIdentitiesResult(s.comparison, r) :
      op === "stockPrice" ? stockPriceResult(s.comparison, r) :
      op === "cutJob" ? { schema: r.schema, complete_inventory: r.complete_inventory,
        allocated_instances: r.inventory?.length, stock_area_m2: r.stock_area_m2,
        external_cut_area_m2: r.external_cut_area_m2, stock_mass_kg: r.stock_mass_kg,
        hardware_execution_authorized: r.hardware_execution_authorized } :
      op === "stock" ? { used_stock_count: r.used_stock_count, used_gross_area_m2: r.used_gross_area_m2,
        external_cut_area_m2: r.external_cut_area_m2, markers: r.markers.map(m => ({ id: m.id, pieces: m.placements.length,
          gross_area_m2: m.gross_area_m2, defect_free_area_m2: m.defect_free_area_m2, utilization: m.utilization,
          stock_mass_kg: m.stock_mass_kg, mass_unavailable: m.mass_unavailable })), limitations: r.limitations } :
      op === "sew" ? sewingResult(s.comparison, r) :
      op === "treatment" ? treatmentResult(s.comparison, r) :
      op === "vapor" ? vaporResult(s.comparison, r) :
      op === "thermalSteady" ? thermalSteadyResult(s.comparison, r, storage, msg.inspectedLayers) :
      op === "thermalPoint" ? thermalPointResult(s.comparison, r) :
      op === "thermalHistory" ? thermalHistoryResult(s.comparison, r, msg.refinements) :
      op === "vaporSurface" ? vaporSurfaceResult(s.comparison, r) :
      op === "heat" || op === "coverage" ? coverageResult(s.comparison, r) :
      op === "pressure" && ["ftx-compressed-thermal-history-report/1", "ftx-compressed-thermal-history-report/2", "ftx-compressed-thermal-history-report/3"].includes(r.schema) ? compressionHistoryResult(s.comparison, r) :
      op === "pressure" && r.schema === "ftx-compression-stack-report/1" ? {
        selected_layer: r.chosen_layer_id, pressure_pa: r.pressure_pa,
        common_pressure_range_pa: r.common_pressure_range_pa, requested_gap_m: r.input.gap_m,
        thickness_m: r.thickness_m, closure_residual_m: r.closure_residual_m,
        normal_force_n: r.normal_force_n, external_work_j: r.external_work_j,
        reference_mass_kg: r.reference_mass_kg, material_resistance_m2_k_w: r.material_resistance_m2_k_w,
        layers: r.layers.map(l => ({ id: l.id, thickness_m: l.thickness_m, closure_m: l.closure_m,
          external_work_j_m2: l.external_work_j_m2, unavailable: l.unavailable,
          discarded_properties: l.conditioned.discarded_properties })),
        no_claim: r.no_claim, next: "Assign the explicitly selected layer above. Change the layer ID and prepare again to select another layer." } :
      op === "pressure" ? { material_id: r.selection.id, pressure_pa: r.input.pressure_pa,
        pressure_range_pa: r.pressure_range_pa, bracket_pa: r.bracket_pa, interpolated: r.interpolated,
        discarded_properties: r.discarded_properties, discarded_responses: r.discarded_responses,
        discarded_structure: r.discarded_structure,
        next: "Review the prepared selection's capabilities, then assign it to the pattern above." } : r;
    s.summary.textContent = text(summary);
    for (const f of msg.files) {
      if (op === "thermalHistory" && f.name === "thermal-history-replay.json") {
        currentHistory = historySample(r);
        compareHistories();
        if (!currentHistory) $("historyDifference").textContent = "To compare histories, use fixed film resistances on both runs. This run uses exterior exchange.";
      }
      if (op === "thermalSteady" && f.name === "thermal-steady-replay.json") {
        const q = r.request;
        steadyHistory = { frozen: f.text, report: r, storage, inspectedLayers: msg.inspectedLayers,
          description: `${q.layers.map(steadyLayerLabel).join(" → ")}. ` +
          `${q.area_m2} m², inside ${q.inside_c} °C, outside ${q.outside_c} °C.` };
        steadyComparison();
      }
      if (op === "thermalPoint" && f.name === "thermal-point-frozen-selection.json" && f.text) {
        thermalInitial = { frozen: f.text, id: r.selection.id, temperature: r.temperature_c };
      }
      if (op === "benchKit" && f.name === "bench-map.svg") continue; // linked with the figure
      const url = link(op, s.links, f);
      if (op === "fold" && f.mime === "text/html") { $("viewer").src = url; $("viewer").hidden = false; }
      if (op === "cut" && f.mime === "image/svg+xml") {
        const preview = f.text && window.workbenchSheetPreview?.(f.text);
        if (preview) urls.get(op).push(preview);
        $("marker").src = $("cutThumbnail").src = preview || url; $("marker").hidden = false;
        const index = Number($("rollPreview").value || 1) - 1, roll = r.rolls?.[index];
        if (roll && Array.isArray(roll.placements) && Number.isFinite(roll.length_m) && Number.isFinite(roll.utilization)) {
          $("cutMaterialName").textContent = roll.material?.authored?.name || roll.material?.authored?.id || "Current roll";
          $("cutOverviewMetrics").textContent = `${roll.placements.length} pieces · ${Math.round(roll.length_m * 1000)} mm of cloth · ${(roll.utilization * 100).toFixed(1)}% yield`;
          $("cutOverview").hidden = false;
        }
      }
      if (op === "stock" && f.mime === "image/svg+xml") { $("stockMarker").src = url; $("stockMarker").hidden = false; }
      if (op === "sewPreview" && f.name === "sewing-preview.svg" && f.mime === "image/svg+xml") {
        $("sewingPreview").src = url; $("sewingPreview").hidden = false;
        $("sewingPreview").alt = `Independent flat source frames for sewing operation ${r.operation}${r.cell ? ` on cell ${r.cell}` : ""}`;
      }
      if (["screen", "study", "scenario"].includes(op) && ["screen-request.json", "study-request.json"].includes(f.name)) {
        detail(s.comparison, `${f.name}: declared objectives, evidence and process policy (display only)`, JSON.parse(f.text));
      }
    }
    // The parsed result is for display only: JSON.stringify changes 1.0/-0.0 and breaks locks.
    if (op === "fold") drape = msg.reportText ? { raw: msg.reportText, status: exchangeStatus(r) } : null;
    if (["exports", "fold"].includes(op)) offerCheckedGarment(op, msg, request);
    if (op === "sew") retainSewingPreview(r, request);
    if (op === "stock") {
      const residual = msg.files.find(f => f.name === "residual-stock-request.json")?.text;
      if (typeof residual === "string") {
        const adopt = document.createElement("button"); adopt.textContent = "Use planned remaining stock";
        adopt.onclick = () => {
          if (!ready || pending || !s.adoptions.includes(adopt)) return;
          selectStockRequest(residual);
        };
        const note = document.createElement("p");
        note.textContent = "Select this only when treating the displayed layout as consumed for your next planned job. " +
          "Consumed regions stay excluded. Existing price locks are retained and may need requalification; no physical cutting is recorded.";
        s.adoptions.push(adopt); s.comparison.append(note, adopt);
      }
    }
  }
}
function selectedFitSource() {
  if (fitMode() === "guided") return guidedFitText;
  if (fitMode() !== "file") throw Error("Choose a selected fit specification or authored fit targets.");
  return roundFiles.has("fit") ? roundFiles.get("fit") : $("fit").files[0];
}
function invalidateFitSource() {
  ++roundRead; roundToken = null; window.opener = null;
  invalidate(["exports", "fold", "heat", "vaporSurface", "coverage", ...guidedSourceStudies("fit")], true);
}
function guidedFitPoint() {
  const value = key => $("guidedFit" + key).value;
  const number = (key, label) => {
    optionalNumberPresent("guidedFit" + key, label);
    return finiteField("guidedFit" + key, label);
  };
  const kind = value("Kind") || "vertical";
  const point = { id: value("Name"), ...(value("Label").trim() ? { label: value("Label") } : {}), kind,
    body: value("Body"), body_scale: number("BodyScale", "body-value multiplier"),
    body_offset_mm: number("BodyOffset", "body-value offset"),
    target_mm: [number("Minimum", "minimum ease"), number("Nominal", "nominal ease"), number("Maximum", "maximum ease")] };
  if (["width", "vertical"].includes(kind)) point.instance = value("Instance");
  if (kind === "vertical") { point.from = value("From"); point.to = value("To"); }
  if (kind === "girth") { point.instances = value("Instances").split(/\r?\n/).filter(line => line.length); point.landmark = value("Landmark"); }
  if (kind === "width") {
    const line = value("Line") || "vertex";
    if (!["vertex", "landmark"].includes(line)) throw Error("Choose a vertex or landmark measuring line.");
    point[line === "vertex" ? "at_vertex" : "landmark"] = value(line === "vertex" ? "Vertex" : "Landmark");
  }
  if (["width", "girth"].includes(kind)) point.dy = number("Dy", "measuring-line shift");
  if (kind === "path") { point.refs = value("Refs").split(/\r?\n/).filter(line => line.length); point.scale = number("Scale", "path-length multiplier"); }
  return point;
}
function editGuidedFit(point) {
  const fields = { Name: point.id, Label: point.label || "", Kind: point.kind, Body: point.body,
    BodyScale: point.body_scale ?? 1, BodyOffset: point.body_offset_mm ?? 0, Instance: point.instance || "",
    From: point.from || "", To: point.to || "", Instances: (point.instances || []).join("\n"),
    Line: point.landmark ? "landmark" : "vertex", Vertex: point.at_vertex || "", Landmark: point.landmark || "",
    Dy: point.dy ?? 0, Refs: (point.refs || []).join("\n"), Scale: point.scale ?? 1,
    Minimum: point.target_mm[0], Nominal: point.target_mm[1], Maximum: point.target_mm[2] };
  for (const [key, value] of Object.entries(fields)) $("guidedFit" + key).value = String(value);
  controls();
}
function saveGuidedFit(points) {
  // Validate the complete replacement before changing the selected contract or its downloads.
  const raw = points.length ? buildGuidedFitSpec(points) : null;
  guidedFitPoints.splice(0, guidedFitPoints.length, ...points); guidedFitText = raw;
  clear(["guidedFit"]); $("guidedFitFiles").replaceChildren(); $("guidedFitTargets").replaceChildren(); guidedFitButtons.length = 0;
  for (const point of guidedFitPoints) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = point.id + ": " + point.kind + ", " + point.body + ", ease " + point.target_mm.join(" / ") + " mm";
    row.append(label);
    for (const [action, run] of [["Edit", () => editGuidedFit(point)], ["Replace", () => {
      const replacement = guidedFitPoints.map(current => current === point ? guidedFitPoint() : current); saveGuidedFit(replacement);
    }], ["Remove", () => saveGuidedFit(guidedFitPoints.filter(current => current !== point))]]) {
      const button = document.createElement("button"); button.type = "button"; button.textContent = action + " " + point.id;
      button.onclick = () => {
        if (!source || fitMode() !== "guided" || !guidedFitPoints.includes(point)) return;
        try { run(); } catch (e) { error(String(e.message || e)); }
      };
      row.append(button); guidedFitButtons.push(button);
    }
    $("guidedFitTargets").append(row);
  }
  $("guidedFitSummary").textContent = raw ? points.length + " saved fit target(s). The downloaded contract is used unchanged by selected fit consumers." : "No fit targets saved. Authoring mode cannot use a previously selected file.";
  if (raw) link("guidedFit", $("guidedFitFiles"), { name: "fit_spec.json", text: raw, mime: "application/json" });
  if (fitMode() === "guided") invalidateFitSource(); else controls();
}
function resetGuidedFit() {
  guidedFitPoints.length = 0; guidedFitText = null; guidedFitButtons.length = 0;
  clear(["guidedFit"]); $("guidedFitFiles").replaceChildren(); $("guidedFitTargets").replaceChildren();
  $("guidedFitSummary").textContent = "No fit targets saved.";
  for (const key of guidedFitFields) $("guidedFit" + key).value =
    ({ Kind: "vertical", Line: "vertex", BodyScale: "1", BodyOffset: "0", Dy: "0", Scale: "1" })[key] ?? "";
}
for (const name of GUIDED_FIT_BODY_MEASUREMENTS) {
  const option = document.createElement("option"); option.value = name; option.textContent = name.replaceAll("_", " "); $("guidedFitBody").append(option);
}
for (const key of guidedFitFields) {
  $("guidedFit" + key).addEventListener("input", controls); $("guidedFit" + key).addEventListener("change", controls);
}
$("fitSource").addEventListener("change", invalidateFitSource);
$("guidedFitAdd").onclick = () => {
  if (!source || fitMode() !== "guided") return;
  try { saveGuidedFit([...guidedFitPoints, guidedFitPoint()]); } catch (e) { error(String(e.message || e)); }
};
$("guidedFitClear").onclick = () => saveGuidedFit([]);
async function read(id, binary = false, inspect = null) {
  if (id === "stockRequest" && selectedStockRequest !== null) return selectedStockRequest;
  if (id === "fit" && fitMode() !== "file") {
    const raw = selectedFitSource(); if (raw === null) throw Error("Save at least one explicit fit target before continuing."); return raw;
  }
  if (!binary && roundFiles.has(id)) return roundFiles.get(id);
  const f = binary && roundFiles.has(id) ? roundFiles.get(id) : $(id).files[0];
  if (!f) throw Error(`Choose ${id} first.`);
  const limit = (id === "bodyFitFile" || id === "drapeNedoWeightsFile" ? 16 : binary ? 256 : 64) * 1024 * 1024;
  const budgetMessage = id === "bodyFitFile" ? "Accepted body-fit report exceeds 16 MiB." : `${id} exceeds its input budget.`;
  if (f.size > limit) throw Error(budgetMessage);
  const bytes = await f.arrayBuffer();
  if (bytes.byteLength > limit) throw Error(budgetMessage);
  if (binary) return bytes;
  const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  const parsed = JSON.parse(raw);
  if (inspect) inspect(parsed);
  return raw;
}
function sheetConditionsSource(id) {
  const mode = sheetConditionsMode(id);
  if (mode === "file") return roundFiles.has(id) ? roundFiles.get(id) : $(id).files[0];
  if (mode !== "form") throw Error("Choose authored uniform conditions or an original conditions file.");
  if (id === "heatConditions") {
    const exterior = exteriorInput("heatExterior", finiteField);
    return buildMaterialSurfaceConditions(filmInput("heat", finiteField, exterior), exterior);
  }
  const form = sheetConditionForms[id];
  return form.build(Object.fromEntries(form.fields.map(([field, key, label]) => {
    const raw = $(field).value.trim();
    if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
    return [key, Number(raw)];
  })));
}
function optionalNumberPresent(id, label) {
  // Number inputs expose incomplete exponents/signs as empty values. They are not omitted policies.
  if ($(id).validity?.badInput) throw Error(`Correct the incomplete ${label} before continuing.`);
  return $(id).value.trim() !== "";
}
function finiteField(id, label) {
  const raw = $(id).value.trim();
  if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
  return Number(raw);
}
function layerBoundary(prefix) {
  return { interface_resistance_m2_k_w: [], area_m2: finiteField(prefix + "Area", "area in square metres"),
    inside_c: finiteField(prefix + "Inside", "inside temperature"), outside_c: finiteField(prefix + "Outside", "outside temperature"),
    inside_resistance_m2_k_w: finiteField(prefix + "InsideFilm", "inside film resistance"),
    outside_resistance_m2_k_w: finiteField(prefix + "OutsideFilm", "outside film resistance") };
}
function activeSteadyLayers() {
  return steadySource() === "comparison" ? comparisonLayers : steadyLayers;
}
function showSteadyLayers() {
  $("steadyLayers").replaceChildren(...(activeSteadyLayers() || []).map(layer => layer.row));
}
function copyReferenceLayers() {
  const q = steadyReference?.report.request, checked = steadyReference?.inspectedLayers;
  if (!q || q.exterior_exchange || q.microclimate_exterior || q.layers.some((_, i) => !checked?.[i]?.source)) return null;
  return q.layers.map((layer, i) => steadyRow(layer, checked[i].source, i, q.interface_resistance_m2_k_w[i - 1]));
}
function steadyNumber(value) {
  return Object.is(value, -0) ? "-0.0" : String(value);
}
function steadyRow(layer, selection, index, resistance) {
  const row = document.createElement("li");
  row.textContent = `${layer.id} · ${layer.expected_sha256.slice(0, 12)} · estimates ${layer.allow_estimates ? "allowed" : "disabled"}`;
  detail(row, "Inspect frozen layer and source identity", layer);
  const replace = document.createElement("button");
  replace.type = "button";
  replace.textContent = `Replace layer ${index + 1} with inspected material`;
  replace.onclick = () => {
    if (activeSteadyLayers()?.[index]?.row === row) addSteadyLayer(index);
  };
  row.append(replace);
  let contact = null;
  if (index) {
    const label = document.createElement("label");
    label.textContent = `Contact between layers ${index} and ${index + 1} (m² K/W)`;
    contact = document.createElement("input");
    contact.type = "number"; contact.step = "any"; contact.min = "0";
    if (resistance !== undefined) contact.value = steadyNumber(resistance);
    contact.addEventListener("input", () => {
      if (["stack", "comparison"].includes(steadySource()) && activeSteadyLayers()?.[index]?.row === row) {
        invalidate(["thermalSteady"], true);
      }
    });
    label.append(contact); row.append(label);
  }
  return { selection, digest: layer.expected_sha256, row, replace, contact, size: new Blob([selection]).size };
}
function addSteadyLayer(index = activeSteadyLayers()?.length) {
  const layers = activeSteadyLayers();
  if (!inspected || pending || !layers || index >= 256) return;
  const layer = JSON.parse(inspected);
  if (!layer.record || !layer.expected_sha256) return error("Inspect a material to freeze its source before adding it.");
  const next = steadyRow(layer, inspected, index);
  if (layers.reduce((sum, entry, i) => i === index ? sum : sum + entry.size, next.size) > 64 * 1024 * 1024) {
    return error("The selected layers exceed the 64 MiB steady request limit.");
  }
  // A contact belongs to a pair of material revisions. Policy alone does not change the pair.
  if (layers[index]?.digest === next.digest) {
    if (next.contact) next.contact.value = layers[index].contact.value;
  } else if (layers[index + 1]) layers[index + 1].contact.value = "";
  layers[index] = next;
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
}
function steadyLayerRequest() {
  const id = steadySource(), comparing = id === "comparison";
  if (comparing && !comparisonLayers) throw Error("Keep a verified fixed-film reference first.");
  const input = comparing ? steadyReference.report.request : { schema: "ftx-thermal-steady/1", ...layerBoundary("steady") };
  if (input.area_m2 <= 0) throw Error("Area must be positive.");
  if (input.inside_resistance_m2_k_w < 0 || input.outside_resistance_m2_k_w < 0) throw Error("Film resistances cannot be negative.");
  if (id === "stack" || comparing) {
    const layers = activeSteadyLayers();
    if (!layers.length) throw Error("Add at least one inspected material.");
    const contacts = layers.slice(1).map(({ contact }, i) => {
      const value = Number(contact.value);
      if (!contact.value.trim() || !Number.isFinite(value) || value < 0) {
        throw Error(`Supply a nonnegative contact resistance between layers ${i + 1} and ${i + 2}.`);
      }
      return steadyNumber(value);
    });
    // Carry the five fixed scalars (including signed zero) and the original Rust layer bytes.
    const boundary = steadyBoundary.map(([, key]) => `"${key}":${steadyNumber(input[key])}`).join(",");
    return `{"schema":"ftx-thermal-steady/1",${boundary},"interface_resistance_m2_k_w":[${contacts.join(",")}],` +
      `"layers":[${layers.map(layer => layer.selection).join(",")}]}`;
  }
  let source = $("selection").value;
  if (id !== "selection") {
    if (!$("steadyConsent").checked) throw Error("Confirm the use of estimates for this example first.");
    if (id === "nist") {
      return JSON.stringify({ ...input, interface_resistance_m2_k_w: [0.005],
        layers: ["nist/7282/aralite", "nist/7282/nomex-iii-defender"].map(id => ({ id, allow_estimates: true })) });
    }
    source = JSON.stringify({ id, allow_estimates: true });
  }
  // Parse one complete object before embedding the original text. Rust resolves its evidence policy.
  const layer = JSON.parse(source);
  if (!layer || typeof layer !== "object" || Array.isArray(layer)) throw Error("Supply one material selection.");
  return JSON.stringify(input).slice(0, -1) + ',"layers":[' + source + ']}';
}
function authoredHistoryRequest() {
  const fromSteady = $("thermalFromSteady").checked;
  if (fromSteady && !steadyHistory) throw Error("Calculate steady heat flow first.");
  if (fromSteady && !steadyHistory.storage.ready) throw Error(steadyHistory.storage.message);
  if (!fromSteady && !thermalInitial) throw Error("Evaluate the selected material at its starting temperature first.");
  const count = (id, label) => {
    const value = finiteField(id, label);
    if (!Number.isSafeInteger(value) || value < 1) throw Error(`Supply a positive whole number for ${label}.`);
    return value;
  };
  const input = { schema: "ftx-thermal-transient/1",
    initial_temperature_c: fromSteady ? finiteField("stackInitial", "initial material temperature") : thermalInitial.temperature,
    cells_per_layer: count("layerCells", "cells per layer"), step_seconds: finiteField("layerStep", "time step"),
    steps: count("layerSteps", "steps"), record_every: count("layerRecord", "recording interval") };
  if (input.step_seconds <= 0) throw Error("Time step must be positive.");
  if (fromSteady) {
    const { range, message } = steadyHistory.storage;
    if (range && (input.initial_temperature_c < range[0] || input.initial_temperature_c > range[1])) {
      throw Error("Starting temperature is outside the supported range. " + message);
    }
    // The Rust steady replay is a compact, sorted object. Only the schema changes.
    // Preserve every source and boundary byte, even signed zero and nested schema fields.
    const suffix = ',"schema":"ftx-thermal-steady/1"}';
    if (!steadyHistory.frozen.endsWith(suffix)) throw Error("Unexpected steady replay format. Rebuild the local workbench.");
    return steadyHistory.frozen.slice(0, -suffix.length) + "," + JSON.stringify(input).slice(1);
  }
  const boundary = layerBoundary("layer");
  if (boundary.area_m2 <= 0) throw Error("Area must be positive.");
  if (boundary.inside_resistance_m2_k_w < 0 || boundary.outside_resistance_m2_k_w < 0) throw Error("Film resistances cannot be negative.");
  // Preserve the worker's exact Rust serialization, including any signed zero in the locked record.
  return JSON.stringify({ ...input, ...boundary }).slice(0, -1) + ',"layers":[' + thermalInitial.frozen + ']}';
}
function recoveryComparisonRequest(history) {
  const source = JSON.parse(history);
  if (source?.schema !== "ftx-relaxation-calibration/1" || source.orthotropic != null ||
      (source.time_bounds_seconds !== undefined && !(Array.isArray(source.time_bounds_seconds) && !source.time_bounds_seconds.length))) {
    throw Error("Choose a relaxation history without a time policy, or turn off comparison to use a complete request.");
  }
  const tolerance = finiteField("recoveryTolerance", "scaled FIT RMS tolerance");
  const threshold = finiteField("recoveryZero", "zero stiffness threshold");
  if (tolerance < 0 || threshold < 0) throw Error("The FIT tolerance and stiffness threshold must be nonnegative.");
  const choice = $("recoveryChoice").value;
  const candidates = [];
  let selected;
  for (let i = 1; i <= 4; i++) {
    const id = $("recoveryName" + i).value.trim(), raw = $("recoveryTimes" + i).value.trim();
    if (!id && !raw) continue;
    if (!id || !raw || candidates.some(c => c.id === id)) throw Error("Give each recovery model a distinct name and its times or ranges.");
    const rows = raw.split(",").map(entry => entry.trim().split(/\s+to\s+/i).map(token => {
      const value = Number(token);
      if (!/^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(token) || !Number.isFinite(value) || value <= 0) {
        throw Error("Use positive seconds, separated by commas. Write a search range as 0.1 to 0.9.");
      }
      return value;
    }));
    const ranges = rows[0].length === 2;
    if (rows.length > (ranges ? 3 : 8) || rows.some(row => row.length !== (ranges ? 2 : 1))) {
      throw Error("Use up to eight fixed times or up to three ranges in each model.");
    }
    // Rust checks ordering, excitation and trial outcomes under one shared work budget.
    const orthotropic = ranges ? { time_bounds_seconds: rows } : { times_seconds: rows.flat() };
    orthotropic.zero_threshold_n_m = threshold;
    candidates.push({ id, orthotropic });
    if (choice === String(i)) selected = id;
  }
  if (candidates.length < 2) throw Error("Supply at least two recovery models.");
  if (choice && !selected) throw Error("The selected model row is empty.");
  // Embed the unchanged acquisition so numbers such as -0.0 keep their source identity.
  const policy = JSON.stringify({ schema: "ftx-relaxation-model-comparison/1", candidates,
    fit_rms_equivalence_scaled: tolerance, select_candidate_id: selected });
  return policy.slice(0, -1) + ',"calibration":' + history + '}';
}
function exteriorControls(prefix, active, filmPrefix, barePrefix = null) {
  const enabled = $(prefix + "Enabled").checked, radiation = $(prefix + "Radiation").value;
  $(prefix + "Controls").hidden = !enabled;
  $(prefix + "RadiationFields").hidden = radiation === "none";
  $(prefix + "ExplicitFields").hidden = radiation !== "explicit";
  for (const suffix of exteriorSuffixes) {
    $(prefix + suffix).disabled = !active || (suffix !== "Enabled" && !enabled) ||
      (["Radiant", "GrayConsent"].includes(suffix) && radiation === "none") ||
      (["Property", "Face"].includes(suffix) && radiation !== "explicit");
  }
  for (const suffix of ["Outside", "OutsideFilm"]) $(filmPrefix + suffix).disabled = !active || enabled;
  if (barePrefix) {
    $(barePrefix + "Controls").hidden = !enabled;
    for (const suffix of filmSuffixes) $(barePrefix + suffix).disabled = !active || !enabled;
  }
}
function microclimateMode() { return $("microclimateMode").value || "file"; }
function microclimateControls() {
  const authored = microclimateMode() === "form", correlation = $("microclimateCorrelation").value || "air";
  const convection = authored && correlation !== "air", natural = convection && correlation === "churchill_chu_vertical_plate";
  const exterior = convection && $("microclimateExterior").checked;
  $("microclimateForm").hidden = !authored; $("microclimateRequest").disabled = authored;
  $("microclimateConvection").hidden = !convection; $("microclimateNatural").hidden = !natural;
  $("microclimateWindField").hidden = !convection || natural; $("microclimateExteriorFields").hidden = !exterior;
  for (const suffix of microclimateFields) $("microclimate" + suffix).disabled = !authored;
  for (const suffix of ["Length", "Exterior"]) $("microclimate" + suffix).disabled ||= !convection;
  $("microclimateWind").disabled ||= !convection || natural;
  for (const suffix of ["Delta", "Gravity"]) $("microclimate" + suffix).disabled ||= !natural;
  for (const suffix of ["Min", "Max", "AllowEstimates"]) $("microclimate" + suffix).disabled ||= !exterior;
}
function guidedMicroclimateRequest() {
  const number = (suffix, label) => {
    const raw = $("microclimate" + suffix).value;
    if (!raw.trim() || !Number.isFinite(Number(raw))) throw Error(`Enter a finite ${label}.`);
    return Number(raw);
  };
  const input = { air: { temperature_c: number("Temperature", "air temperature"),
    pressure_pa: number("Pressure", "absolute air pressure"), relative_humidity: number("Humidity", "relative humidity") / 100 } };
  const correlation = $("microclimateCorrelation").value || "air";
  if (correlation !== "air") {
    input.convection = { correlation, characteristic_length_m: number("Length", "characteristic length"),
      ...(correlation === "churchill_chu_vertical_plate" ? {
        delta_t_k: number("Delta", "absolute surface/air temperature difference"), gravity_m_s2: number("Gravity", "gravity"),
      } : { wind_speed_m_s: number("Wind", "wind speed") }) };
    if ($("microclimateExterior").checked) Object.assign(input.convection, {
      surface_temperature_range_c: [number("Min", "minimum surface temperature"), number("Max", "maximum surface temperature")],
      allow_estimates: $("microclimateAllowEstimates").checked,
    });
  }
  return buildMicroclimateRequest(input);
}
function microclimateResult(parent, report) {
  microclimateExterior = null; microclimateExteriorProblem = ""; $("microclimateReplace").checked = false;
  try { microclimateExterior = buildMicroclimateExteriorExchange(report); }
  catch (failure) { microclimateExteriorProblem = failure.message; }
  const air = table(parent, "Air properties from the native model", ["Quantity", "Value", "Unit"]);
  for (const [label, field, unit] of [["Temperature", "temperature_c", "°C"], ["Absolute pressure", "pressure_pa", "Pa"],
    ["Relative humidity", "relative_humidity", "fraction"], ["Water mole fraction", "water_mole_fraction", "fraction"],
    ["Density", "density_kg_m3", "kg/m³"], ["Specific heat", "specific_heat_cp_j_kg_k", "J/(kg K)"],
    ["Thermal conductivity", "thermal_conductivity_w_m_k", "W/(m K)"], ["Prandtl number", "prandtl", "1"]]) {
    cells(air, [label, metric(report.air?.[field]), unit]);
  }
  if (report.convection) {
    const convection = report.convection, values = table(parent, "Validity-gated convection estimate", ["Quantity", "Value"]);
    cells(values, ["Correlation", convection.name]); cells(values, ["Reference", convection.citation]);
    cells(values, ["Nusselt number", metric(convection.nu)]); cells(values, ["Coefficient (W/m² K)", metric(convection.h_w_m2_k)]);
    cells(values, ["Model discrepancy allowance (fraction; not a confidence interval)", metric(convection.discrepancy_rel)]);
    for (const [key, value] of Object.entries(convection.groups || {})) cells(values, [key, metric(value)]);
    if (convection.exterior && typeof convection.exterior === "object") {
      const ext = convection.exterior;
      const extTable = table(parent, "Prepared constant exterior boundary record (Estimate)", ["Field", "Value"]);
      cells(extTable, ["Outside air temperature (°C)", metric(ext.air_c)]);
      cells(extTable, ["Convection coefficient (W/m² K)", metric(ext.convection_w_m2_k)]);
      cells(extTable, ["Qualified surface-temperature range (°C)",
        Array.isArray(ext.surface_temperature_range_c) && ext.surface_temperature_range_c.length === 2
          ? `${metric(ext.surface_temperature_range_c[0])} to ${metric(ext.surface_temperature_range_c[1])}` : "—"]);
      cells(extTable, ["Evidence status", ext.convection_evidence || "—"]);
      cells(extTable, ["Estimate consent", ext.allow_estimates === true ? "Yes" : "No"]);
      if (ext.convection_source?.reference) cells(extTable, ["Source reference", ext.convection_source.reference]);
    }
  }
  if (report.enclosure && typeof report.enclosure === "object") {
    const enc = report.enclosure;
    const closure = table(parent, "Gray-diffuse radiative enclosure closure", ["Quantity", "Value"]);
    cells(closure, ["Enclosure energy closure Σ Q_i (W)", metric(enc.enclosure_energy_closure_w)]);
    cells(closure, ["Max linear residual (W/m²)", metric(enc.linear_residual_max_w_m2)]);
    cells(closure, ["Max reciprocity residual", metric(enc.max_reciprocity_residual)]);
    if (Array.isArray(enc.radiosity_w_m2) && enc.radiosity_w_m2.length) {
      const surfaces = table(parent, "Enclosure surface radiosity exchange",
        ["Surface", "Radiosity J (W/m²)", "Irradiation G (W/m²)", "Net outward flux q (W/m²)", "Net outward heat Q (W)"]);
      for (let i = 0; i < enc.radiosity_w_m2.length; i += 1) {
        cells(surfaces, [String(i), metric(enc.radiosity_w_m2[i]), metric(enc.irradiation_w_m2?.[i]),
          metric(enc.net_outward_flux_w_m2?.[i]), metric(enc.net_outward_heat_w?.[i])]);
      }
    }
  }
  const note = document.createElement("p"); note.textContent = report.no_claim || "Model estimates only; no measured garment film, comfort or fit claim.";
  parent.append(note);
}
function viscoMode() { return $("viscoMode").value || "file"; }
function viscoControls() {
  const authored = viscoMode() === "form", replay = authored && $("viscoReplayEnabled").checked;
  $("viscoForm").hidden = !authored; $("viscoRequest").disabled = authored;
  $("viscoReplayFields").hidden = !replay;
  for (const suffix of viscoFields) $("visco" + suffix).disabled = !authored;
  for (const suffix of ["ReplayDt", "ReplayStrains"]) $("visco" + suffix).disabled ||= !replay;
}
function guidedViscoRequest() {
  const number = (suffix, label) => {
    const raw = $("visco" + suffix).value;
    if (!raw.trim() || !Number.isFinite(Number(raw))) throw Error(`Enter a finite ${label}.`);
    return Number(raw);
  };
  const input = {
    e0: number("E0", "equilibrium modulus E0"),
    e_inf: number("EInf", "instantaneous modulus E_inf"),
    alpha: number("Alpha", "fractional order alpha"),
    tau_s: number("TauS", "relaxation time tau_s"),
    f_lo_hz: number("FLoHz", "lower frequency f_lo_hz"),
    f_hi_hz: number("FHiHz", "upper frequency f_hi_hz"),
    n_terms: number("NTerms", "Prony term count n_terms"),
    rel_tol: number("RelTol", "relative tolerance rel_tol"),
  };
  if ($("viscoReplayEnabled").checked) {
    const dt_s = number("ReplayDt", "replay step duration dt_s");
    const tokens = $("viscoReplayStrains").value.trim().split(/[\s,]+/).filter(Boolean);
    if (!tokens.length) throw Error("Enter at least one finite strain value for replay.");
    input.replay_steps = tokens.map(token => {
      const strain = Number(token);
      if (!Number.isFinite(strain)) throw Error("Every replay strain must be a finite number.");
      return { dt_s, strain };
    });
  }
  return buildViscoLoweringRequest(input);
}
function lowerViscoResult(parent, report) {
  const terms = Array.isArray(report.terms) ? report.terms : [];
  const summary = table(parent, "Certified fractional-Zener Prony lowering", ["Quantity", "Value"]);
  cells(summary, ["Equilibrium modulus E_eq", metric(report.e_eq)]);
  cells(summary, ["Certified frequency band (Hz)", Array.isArray(report.band_hz) && report.band_hz.length === 2
    ? `${metric(report.band_hz[0])} to ${metric(report.band_hz[1])}` : "—"]);
  cells(summary, ["Supremum relative complex-modulus error", metric(report.sup_rel_err)]);
  cells(summary, ["Verification points", metric(report.verification_points)]);
  cells(summary, ["Active Prony branches", String(terms.length)]);
  if (terms.length) {
    const branches = table(parent, "Lowered Maxwell–Prony branches", ["Branch", "Modulus E_j", "Relaxation time τ_j (s)"]);
    for (let i = 0; i < terms.length; i += 1) {
      cells(branches, [String(i + 1), metric(terms[i]?.modulus), metric(terms[i]?.tau_s)]);
    }
  }
  if (report.replay && typeof report.replay === "object") {
    const rep = report.replay;
    const ledger = table(parent, "Exact-exponential strain replay ledger", ["Quantity", "Value"]);
    cells(ledger, ["Replay steps", String(Array.isArray(rep.steps) ? rep.steps.length : 0)]);
    cells(ledger, ["Final time (s)", metric(rep.final_time_s)]);
    cells(ledger, ["Final strain", metric(rep.final_strain)]);
    cells(ledger, ["Final stress", metric(rep.final_stress)]);
    cells(ledger, ["External work", metric(rep.work)]);
    cells(ledger, ["Stored elastic energy", metric(rep.stored)]);
    cells(ledger, ["Viscous dissipation", metric(rep.dissipated)]);
  }
  const note = document.createElement("p");
  note.textContent = report.no_claim || "Certified in-band Prony approximation only; not empirical textile characterization or physical fit.";
  parent.append(note);
}
function microclimateAdoptionControls() {
  const prefix = $("microclimateTarget").value || "heatExterior", known = Object.hasOwn(microclimateTargets, prefix);
  const active = known && !$(prefix + "Enabled").disabled;
  $("microclimateApply").disabled = !ready || !microclimateExterior || !active || !$("microclimateReplace").checked;
  $("microclimateAdoptionStatus").textContent = !microclimateExterior ? microclimateExteriorProblem ||
    "Evaluate a convection request with a declared exterior range and explicit estimate consent before copying." :
    !active ? "Enable the chosen heat consumer and its authored controls before copying. Original-file environments are not overwritten." :
      `Ready to copy the current native convection estimate into ${microclimateTargets[prefix]}. Confirm replacement of that draft's convection only.`;
}
function applyMicroclimateExterior() {
  const prefix = $("microclimateTarget").value || "heatExterior";
  if (!ready || !microclimateExterior || !$("microclimateReplace").checked ||
      !Object.hasOwn(microclimateTargets, prefix) || $(prefix + "Enabled").disabled) {
    microclimateAdoptionControls(); return;
  }
  const exterior = microclimateExterior;
  for (const [suffix, value] of Object.entries({ Air: exterior.air_c, Coefficient: exterior.convection_w_m2_k,
    Min: exterior.surface_temperature_range_c[0], Max: exterior.surface_temperature_range_c[1],
    Reference: exterior.convection_source.reference, Date: exterior.convection_source.accessed_on,
    Note: exterior.convection_source.note, Conditions: exterior.convection_conditions, Evidence: exterior.convection_evidence })) {
    $(prefix + suffix).value = String(value);
  }
  $(prefix + "Enabled").checked = true; $(prefix + "AllowEstimates").checked = exterior.allow_estimates;
  $("microclimateReplace").checked = false;
  if (prefix === "heatExterior") invalidate(["heat", ...guidedSourceStudies("heatConditions")], true);
  else if (prefix === "guidedCoverageExterior") changedGuidedScenarioDraft();
  else controls();
  $("microclimateAdoptionStatus").textContent = `Copied native convection to ${microclimateTargets[prefix]}; its radiation is unchanged. ` +
    (motionExteriorPrefixes.includes(prefix) ? "Save or replace a motion endpoint to use this draft. Saved endpoints and named cases are unchanged." :
      "Review the environment and rerun the heat study, or save a new named case. Existing named cases are unchanged.");
}
function exteriorInput(prefix, number) {
  if (!$(prefix + "Enabled").checked) return null;
  const mode = $(prefix + "Radiation").value;
  if (!["none", "explicit", "automatic"].includes(mode)) throw Error("Choose convection alone, an exact optical face, or a qualified material face mapping.");
  const exterior = { air_c: number(prefix + "Air", "exterior air temperature"),
    convection_w_m2_k: number(prefix + "Coefficient", "prescribed convection coefficient"),
    surface_temperature_range_c: [number(prefix + "Min", "minimum qualified surface temperature"),
      number(prefix + "Max", "maximum qualified surface temperature")],
    convection_source: { reference: $(prefix + "Reference").value, accessed_on: $(prefix + "Date").value,
      note: $(prefix + "Note").value },
    convection_evidence: $(prefix + "Evidence").value, convection_conditions: $(prefix + "Conditions").value,
    allow_estimates: $(prefix + "AllowEstimates").checked };
  if (mode !== "none") exterior.radiation = { ambient_c: number(prefix + "Radiant", "radiant enclosure temperature"),
    ...(mode === "automatic" ? { automatic_material_face: true } : {
      emissivity_property: $(prefix + "Property").value, exposed_face: $(prefix + "Face").value }),
    allow_opaque_gray_approximation: $(prefix + "GrayConsent").checked };
  return buildMaterialExteriorExchange(exterior);
}
function filmInput(prefix, number, exterior = null) {
  return { inside_c: number(prefix + "Inside", "inside reservoir temperature"),
    outside_c: exterior ? exterior.air_c : number(prefix + "Outside", "outside reservoir temperature"),
    inside_resistance_m2_k_w: number(prefix + "InsideFilm", "inside film resistance"),
    outside_resistance_m2_k_w: exterior ? 0 : number(prefix + "OutsideFilm", "outside film resistance") };
}
function checkedTimeSubdivision(value) {
  if (value === undefined) return undefined;
  if (!value || typeof value !== "object" || Array.isArray(value) ||
      Object.keys(value).length !== 2 || Object.keys(value).some(key => !["max_halvings", "max_trials"].includes(key)) ||
      !Number.isSafeInteger(value.max_halvings) || value.max_halvings < 0 || value.max_halvings > 16 ||
      !Number.isSafeInteger(value.max_trials) || value.max_trials < 1 || value.max_trials > 65535) {
    throw Error("Time subdivision needs only max_halvings (whole 0–16) and max_trials (whole 1–65535).");
  }
  return { max_halvings: value.max_halvings, max_trials: value.max_trials };
}
function drapeTimeSubdivision() {
  if (!$("splitTimeSteps").checked) return undefined;
  const halvings = $("timeMaxHalvings").value.trim(), trials = $("timeMaxTrials").value.trim();
  if (!halvings || !trials) throw Error("Supply both time-subdivision limits.");
  return checkedTimeSubdivision({ max_halvings: Number(halvings), max_trials: Number(trials) });
}
function setTimeSubdivision(value) {
  const settings = checkedTimeSubdivision(value);
  $("splitTimeSteps").checked = settings !== undefined;
  $("timeMaxHalvings").value = String(settings?.max_halvings ?? 8);
  $("timeMaxTrials").value = String(settings?.max_trials ?? 4096);
  for (const id of ["timeMaxHalvings", "timeMaxTrials"]) $(id).disabled = settings === undefined;
}
function checkedNewtonStrategy(value) {
  if (value === undefined) return undefined;
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw Error("Newton strategy must be a valid tagged solver object.");
  }
  const keys = Object.keys(value);
  if (value.kind === "projected_newton" && keys.length === 1) return undefined;
  if (value.kind === "adaptive_ilu" && keys.length === 3 &&
      keys.every(key => ["kind", "pcg_iters", "max_shifts"].includes(key)) &&
      value.pcg_iters === 64 && value.max_shifts === 4) {
    return { kind: "adaptive_ilu", pcg_iters: 64, max_shifts: 4 };
  }
  if (value.kind === "trust_region_steihaug" && keys.length === 5 &&
      keys.every(key => ["kind", "initial_radius", "max_radius", "min_radius", "cg_iters"].includes(key)) &&
      value.initial_radius === 0.05 && value.max_radius === 0.5 && value.min_radius === 1e-12 && value.cg_iters === 0) {
    return { kind: "trust_region_steihaug", initial_radius: 0.05, max_radius: 0.5, min_radius: 1e-12, cg_iters: 0 };
  }
  if (value.kind === "nedo" && keys.length === 6 &&
      keys.every(key => ["kind", "iterations", "polish", "truncation", "inertial_predictor", "monotone_guard"].includes(key)) &&
      Number.isSafeInteger(value.iterations) && value.iterations >= 1 && value.iterations <= 128 &&
      ["projected_newton", "fixed_iterations"].includes(value.polish) &&
      value.truncation === "dat" && value.inertial_predictor === true && value.monotone_guard === true) {
    return {
      kind: "nedo", iterations: value.iterations, polish: value.polish, truncation: "dat",
      inertial_predictor: true, monotone_guard: true,
    };
  }
  throw Error("Newton strategy must match one of the supported workbench presets (projected_newton, adaptive_ilu, trust_region_steihaug, or nedo).");
}
function drapeNewtonStrategy() {
  const mode = $("drapeNewtonStrategy").value;
  if (mode === "projected") return undefined;
  if (mode === "adaptive_ilu") return { kind: "adaptive_ilu", pcg_iters: 64, max_shifts: 4 };
  if (mode === "trust_region") return { kind: "trust_region_steihaug", initial_radius: 0.05, max_radius: 0.5, min_radius: 1e-12, cg_iters: 0 };
  if (mode === "nedo" || mode === "nedo_fixed") {
    const raw = $("drapeNedoIterations").value.trim();
    const iterations = Number(raw);
    if (!raw || !Number.isSafeInteger(iterations) || iterations < 1 || iterations > 128) {
      throw Error("NeDO iterations must be a whole number from 1 to 128.");
    }
    return {
      kind: "nedo",
      iterations,
      polish: mode === "nedo_fixed" ? "fixed_iterations" : "projected_newton",
      truncation: "dat",
      inertial_predictor: true,
      monotone_guard: true,
    };
  }
  throw Error("Choose Projected Newton, Adaptive ILU-PCG, Trust-region Steihaug, NeDO, or NeDO fixed-budget.");
}
function setNewtonStrategy(value) {
  const strategy = checkedNewtonStrategy(value);
  $("drapeNewtonStrategy").value = strategy === undefined ? "projected" :
    strategy.kind === "adaptive_ilu" ? "adaptive_ilu" :
    strategy.kind === "trust_region_steihaug" ? "trust_region" :
    strategy.polish === "fixed_iterations" ? "nedo_fixed" : "nedo";
  $("drapeNedoIterations").value = String(strategy?.kind === "nedo" ? strategy.iterations : 8);
  $("drapeNedoIterations").disabled = strategy?.kind !== "nedo";
}
function scenarioNeedsNedo(scenarioText) {
  let doc;
  try { doc = JSON.parse(scenarioText); } catch { return false; }
  if (!doc || typeof doc !== "object") return false;
  if (doc.schema === "ftx-drape-scenario-matrix/1" && Array.isArray(doc.cases)) {
    return doc.cases.some(c => c?.scenario?.options?.newton_strategy?.kind === "nedo");
  }
  return doc.options?.newton_strategy?.kind === "nedo";
}
async function readLocalNedoWeights() {
  if (!has("drapeNedoWeightsFile")) {
    throw Error("Choose a local .ftxnedo or .nedo NeDO weights file in Section 3 before running NeDO.");
  }
  const bytes = await read("drapeNedoWeightsFile", true);
  if (!bytes || bytes.byteLength === 0) {
    throw Error("Local NeDO weights file must be nonempty (1 byte to 16 MiB).");
  }
  return bytes;
}
function checkedIntegrator(value) {
  if (value === undefined) return undefined;
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw Error("Time integrator must be a valid tagged object.");
  }
  const keys = Object.keys(value);
  if (value.kind === "implicit_euler" && keys.length === 1) return undefined;
  if (value.kind === "generalized_alpha" && keys.length === 2 &&
      keys.every(key => ["kind", "rho_inf"].includes(key)) &&
      Number.isFinite(value.rho_inf) && value.rho_inf >= 0 && value.rho_inf <= 1) {
    return { kind: "generalized_alpha", rho_inf: value.rho_inf };
  }
  throw Error("Time integrator must be implicit_euler or generalized_alpha with finite rho_inf in [0, 1].");
}
function drapeIntegrator() {
  const mode = $("drapeIntegrator").value;
  if (mode === "implicit_euler") return undefined;
  if (mode === "generalized_alpha") {
    const raw = $("drapeRhoInf").value.trim();
    if (!raw) throw Error("Supply a finite Generalized-α spectral radius rho_inf from 0 to 1.");
    return checkedIntegrator({ kind: "generalized_alpha", rho_inf: Number(raw) });
  }
  throw Error("Choose Implicit Euler or Generalized-α time integration.");
}
function setIntegrator(value) {
  const integrator = checkedIntegrator(value);
  $("drapeIntegrator").value = integrator === undefined ? "implicit_euler" : "generalized_alpha";
  $("drapeRhoInf").value = String(integrator?.rho_inf ?? 0);
  $("drapeRhoInf").disabled = integrator === undefined;
}
function checkedDrapeSchedule(settings) {
  if (!settings || typeof settings !== "object" || Array.isArray(settings)) return undefined;
  const keys = ["step_s", "sew_steps", "drape_steps", "newton_tol_m_s"];
  if (!keys.some(key => settings[key] !== undefined)) return undefined;
  if (settings.step_s !== undefined && (typeof settings.step_s !== "number" || !Number.isFinite(settings.step_s) || settings.step_s <= 0)) {
    throw Error("Custom time step step_s must be finite and positive.");
  }
  if (settings.sew_steps !== undefined && (!Number.isSafeInteger(settings.sew_steps) || settings.sew_steps < 0 || settings.sew_steps > 512)) {
    throw Error("Custom sewing step count must be a whole number from 0 to 512.");
  }
  if (settings.drape_steps !== undefined && (!Number.isSafeInteger(settings.drape_steps) || settings.drape_steps < 0 || settings.drape_steps > 512)) {
    throw Error("Custom gravity step count must be a whole number from 0 to 512.");
  }
  if (settings.newton_tol_m_s !== undefined && (typeof settings.newton_tol_m_s !== "number" || !Number.isFinite(settings.newton_tol_m_s) || settings.newton_tol_m_s <= 0)) {
    throw Error("Custom Newton tolerance newton_tol_m_s must be finite and positive.");
  }
  const schedule = {
    step_s: settings.step_s ?? (1 / 24),
    sew_steps: settings.sew_steps ?? 12,
    drape_steps: settings.drape_steps ?? 36,
    newton_tol_m_s: settings.newton_tol_m_s ?? 1e-3,
  };
  if (schedule.sew_steps + schedule.drape_steps < 6) {
    throw Error("Custom schedule needs at least 6 combined sewing and gravity steps.");
  }
  const longestSew = settings.two_start ? Math.max(schedule.sew_steps, 18) : schedule.sew_steps;
  if (longestSew + schedule.drape_steps + (settings.max_settle_steps ?? 0) > 512) {
    throw Error("Configured fold exceeds the 512-step browser work budget per sewing path (sew + drape + settle).");
  }
  return schedule;
}
function drapeSchedule(twoStart, maxSettle) {
  if (!$("customDrapeSchedule").checked) return undefined;
  const stepRaw = $("drapeStepS").value.trim(), sewRaw = $("drapeSewSteps").value.trim(),
    drapeRaw = $("drapeDrapeSteps").value.trim(), tolRaw = $("drapeNewtonTol").value.trim();
  if (!stepRaw || !sewRaw || !drapeRaw || !tolRaw) {
    throw Error("Supply finite step size, sewing steps, gravity steps and Newton tolerance.");
  }
  return checkedDrapeSchedule({
    step_s: Number(stepRaw), sew_steps: Number(sewRaw), drape_steps: Number(drapeRaw),
    newton_tol_m_s: Number(tolRaw), two_start: twoStart, max_settle_steps: maxSettle
  });
}
function setDrapeSchedule(settings) {
  const schedule = checkedDrapeSchedule(settings);
  $("customDrapeSchedule").checked = schedule !== undefined;
  $("drapeStepS").value = String(schedule?.step_s ?? (1 / 24));
  $("drapeSewSteps").value = String(schedule?.sew_steps ?? 12);
  $("drapeDrapeSteps").value = String(schedule?.drape_steps ?? 36);
  $("drapeNewtonTol").value = String(schedule?.newton_tol_m_s ?? 0.001);
  for (const id of ["drapeStepS", "drapeSewSteps", "drapeDrapeSteps", "drapeNewtonTol"]) $(id).disabled = schedule === undefined;
}
function checkedElasticHoldSteps(value, drapeSteps = 36) {
  if (value === undefined) return 0;
  if (!Number.isSafeInteger(value) || value < 0 || value > drapeSteps) {
    throw Error(`Elastic hold window must be a whole number from 0 to the declared gravity steps (${drapeSteps}).`);
  }
  return value;
}
function drapeElasticHoldSteps(drapeSteps = 36) {
  const raw = $("elasticHoldSteps").value.trim();
  if (!raw) throw Error("Supply a whole elastic hold window (0 disables).");
  return checkedElasticHoldSteps(Number(raw), drapeSteps);
}
function setElasticHoldSteps(value, drapeSteps = 36) {
  $("elasticHoldSteps").value = String(checkedElasticHoldSteps(value, drapeSteps));
}
// The engine's own default (N); left out of the settings, so an ordinary drape keeps its bytes.
const DEFAULT_ELASTIC_EA_N = 15;
function checkedElasticEa(value) {
  if (value === undefined) return DEFAULT_ELASTIC_EA_N;
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw Error("Elastic stiffness must be a finite number of newtons, zero or more (0 is no elastic).");
  }
  return value;
}
function drapeElasticEa() {
  const raw = $("drapeElasticEa").value.trim();
  if (!raw) throw Error("Supply the elastic stiffness in newtons (0 is no elastic).");
  return checkedElasticEa(Number(raw));
}
function setElasticEa(value) {
  $("drapeElasticEa").value = String(checkedElasticEa(value));
}
// The engine's own default (mm), left out of the settings too. A finer mesh is outside the browser's budget.
const DEFAULT_SPACING_MM = 12;
function checkedSpacing(value) {
  if (value === undefined) return DEFAULT_SPACING_MM;
  if (typeof value !== "number" || !(value >= 12 && value <= 24)) throw Error("Mesh spacing must be from 12 to 24 mm.");
  return value;
}
function drapeSpacing() {
  const raw = $("drapeSpacing").value.trim();
  if (!raw) throw Error("Supply the mesh spacing in millimetres, from 12 to 24.");
  return checkedSpacing(Number(raw));
}
function setSpacing(value) {
  $("drapeSpacing").value = String(checkedSpacing(value));
}
function checkedStaticEquilibrium(value) {
  if (value === undefined) return undefined;
  if (!value || typeof value !== "object" || Array.isArray(value) ||
      Object.keys(value).length !== 2 ||
      Object.keys(value).some(key => !["correction_tolerance_m", "max_newton_iterations"].includes(key)) ||
      typeof value.correction_tolerance_m !== "number" || !Number.isFinite(value.correction_tolerance_m) ||
      value.correction_tolerance_m <= 0 || !Number.isFinite(value.correction_tolerance_m * 1e3) ||
      !Number.isSafeInteger(value.max_newton_iterations) || value.max_newton_iterations < 1 || value.max_newton_iterations > 1000) {
    throw Error("Static equilibrium needs finite positive correction_tolerance_m and max_newton_iterations (whole 1–1000).");
  }
  return { correction_tolerance_m: value.correction_tolerance_m, max_newton_iterations: value.max_newton_iterations };
}
function drapeStaticEquilibrium() {
  if (!$("staticEquilibrium").checked) return undefined;
  const tolRaw = $("staticTolMm").value.trim(), iterRaw = $("staticMaxNewton").value.trim();
  if (!tolRaw || !iterRaw) throw Error("Supply finite static correction tolerance (mm) and max Newton iterations.");
  const tolMm = Number(tolRaw);
  if (!Number.isFinite(tolMm) || tolMm <= 0) throw Error("Static correction tolerance (mm) must be finite and positive.");
  return checkedStaticEquilibrium({ correction_tolerance_m: tolMm * 1e-3, max_newton_iterations: Number(iterRaw) });
}
function setStaticEquilibrium(value) {
  const eq = checkedStaticEquilibrium(value);
  $("staticEquilibrium").checked = eq !== undefined;
  $("staticTolMm").value = String(eq !== undefined ? eq.correction_tolerance_m * 1e3 : 0.001);
  $("staticMaxNewton").value = String(eq?.max_newton_iterations ?? 300);
  for (const id of ["staticTolMm", "staticMaxNewton"]) $(id).disabled = eq === undefined;
}
const DEFAULT_AIR_DRAG = Object.freeze({ rho_air_kg_m3: 1.225, c_normal: 1.2, c_tangent: 0.05, eps_v_m_s: 1e-3 });
const DEFAULT_ADAPTIVE_BARRIER = Object.freeze({
  target_gap_fraction: 0.5, min_gap_fraction: 0.05, growth_factor: 2.0,
  membrane_floor_scale: 1e-5, kappa_min: 1e-3, kappa_max: 1e5,
});
const REALISM_SUFFIXES = [
  "BendingModel", "CompressionModel", "AirDrag", "AirWindX", "AirWindY", "AirWindZ", "RayleighMembraneS", "RayleighBendingS",
  "AdaptiveBarrier", "StickSlip", "StickSlipMus", "StickSlipMuk", "StickSlipV",
  "SelfStickSlip", "SelfStickSlipMus", "SelfStickSlipMuk", "SelfStickSlipV",
  "AdaptiveMesh", "MeshMinMm", "MeshCvt", "MeshTurnRad", "MeshGather",
  "Construction", "HemWidthMm", "HemMassMult", "HemBendMult", "SeamWidthMm", "SeamMassMult", "SeamBendMult",
  "StartRepulsion", "RepulsionMm", "RepulsionStiffness", "RepulsionPeriod", "RepulsionMaxChecks",
];
const REALISM_NUM_SUFFIXES = [
  "AirWindX", "AirWindY", "AirWindZ", "RayleighMembraneS", "RayleighBendingS",
  "StickSlipMus", "StickSlipMuk", "StickSlipV",
  "SelfStickSlipMus", "SelfStickSlipMuk", "SelfStickSlipV",
  "MeshMinMm", "MeshCvt", "MeshTurnRad", "MeshGather",
  "HemWidthMm", "HemMassMult", "HemBendMult", "SeamWidthMm", "SeamMassMult", "SeamBendMult",
  "RepulsionMm", "RepulsionStiffness", "RepulsionPeriod", "RepulsionMaxChecks",
];
function checkedRealismOptions(settings, maxSpacing = 12) {
  if (!settings || typeof settings !== "object" || Array.isArray(settings)) return {};
  const out = {};
  if (settings.bending_model !== undefined) {
    if (settings.bending_model === "discrete_shells") out.bending_model = "discrete_shells";
    else if (settings.bending_model !== "quadratic") throw Error("Bending model must be quadratic or discrete_shells.");
  }
  if (settings.compression_model !== undefined) {
    if (settings.compression_model === "principal") out.compression_model = "principal";
    else if (settings.compression_model !== "axis_aligned") throw Error("Compression model must be axis_aligned or principal.");
  }
  if (settings.damping !== undefined) {
    const d = settings.damping;
    const allowed = ["air_drag", "rayleigh_membrane_s", "rayleigh_bending_s"];
    if (!d || typeof d !== "object" || Array.isArray(d) || Object.keys(d).some(k => !allowed.includes(k))) {
      throw Error("Damping options must contain only air_drag, rayleigh_membrane_s, or rayleigh_bending_s.");
    }
    const damp = {};
    if (d.air_drag !== undefined) {
      const a = d.air_drag;
      const aReq = ["rho_air_kg_m3", "c_normal", "c_tangent", "eps_v_m_s"];
      const aKeys = [...aReq, "air_velocity_m_s"];
      if (!a || typeof a !== "object" || Array.isArray(a) ||
          Object.keys(a).some(k => !aKeys.includes(k)) ||
          aReq.some(k => !Object.hasOwn(a, k) || typeof a[k] !== "number" || !Number.isFinite(a[k])) ||
          aReq.some(k => a[k] !== DEFAULT_AIR_DRAG[k])) {
        throw Error("Air drag must match the supported workbench preset (ρ=1.225, Cn=1.2, Ct=0.05, eps_v=1e-3, plus optional air_velocity_m_s).");
      }
      const dragOut = { ...DEFAULT_AIR_DRAG };
      if (Object.hasOwn(a, "air_velocity_m_s")) {
        const w = a.air_velocity_m_s;
        if (!Array.isArray(w) || w.length !== 3 || w.some(c => typeof c !== "number" || !Number.isFinite(c))) {
          throw Error("Air drag air_velocity_m_s must be a 3-element array of finite numbers in m/s.");
        }
        const w2 = w[0] * w[0] + w[1] * w[1] + w[2] * w[2];
        const w3 = w2 * Math.sqrt(w2);
        if (!Number.isFinite(w2) || !Number.isFinite(w3) || !Number.isFinite(a.rho_air_kg_m3 * (a.c_normal + a.c_tangent) * w3)) {
          throw Error("Air drag air_velocity_m_s overflows aerodynamic drag arithmetic.");
        }
        if (w[0] !== 0 || w[1] !== 0 || w[2] !== 0) {
          dragOut.air_velocity_m_s = [w[0] === 0 ? 0 : w[0], w[1] === 0 ? 0 : w[1], w[2] === 0 ? 0 : w[2]];
        }
      }
      damp.air_drag = dragOut;
    }
    for (const key of ["rayleigh_membrane_s", "rayleigh_bending_s"]) {
      if (d[key] !== undefined) {
        if (typeof d[key] !== "number" || !Number.isFinite(d[key]) || d[key] < 0) {
          throw Error(`${key} must be a finite nonnegative duration in seconds.`);
        }
        if (d[key] > 0) damp[key] = d[key];
      }
    }
    if (Object.keys(damp).length > 0) out.damping = damp;
  }
  if (settings.adaptive_barrier !== undefined) {
    const b = settings.adaptive_barrier;
    const bKeys = ["target_gap_fraction", "min_gap_fraction", "growth_factor", "membrane_floor_scale", "kappa_min", "kappa_max"];
    if (!b || typeof b !== "object" || Array.isArray(b) || Object.keys(b).length !== 6 ||
        Object.keys(b).some(k => !bKeys.includes(k)) || bKeys.some(k => typeof b[k] !== "number" || !Number.isFinite(b[k])) ||
        bKeys.some(k => b[k] !== DEFAULT_ADAPTIVE_BARRIER[k])) {
      throw Error("Adaptive barrier policy must match the supported workbench preset.");
    }
    out.adaptive_barrier = { ...DEFAULT_ADAPTIVE_BARRIER };
  }
  for (const key of ["stick_slip", "self_stick_slip"]) {
    if (settings[key] !== undefined) {
      const s = settings[key];
      const sKeys = ["mu_s", "mu_k", "transition_v_m_s"];
      if (!s || typeof s !== "object" || Array.isArray(s) || Object.keys(s).length !== 3 ||
          Object.keys(s).some(k => !sKeys.includes(k)) || sKeys.some(k => typeof s[k] !== "number" || !Number.isFinite(s[k])) ||
          s.mu_k < 0 || s.mu_s < s.mu_k || s.transition_v_m_s <= 0) {
        throw Error("Stick-slip friction requires 0 <= mu_k <= mu_s and positive transition_v_m_s.");
      }
      if (key === "self_stick_slip" && settings.self_contact_mm === 0) {
        throw Error("Cloth-cloth self stick-slip friction requires self-contact to be enabled.");
      }
      out[key] = { mu_s: s.mu_s, mu_k: s.mu_k, transition_v_m_s: s.transition_v_m_s };
    }
  }
  if (settings.mesh !== undefined) {
    const m = settings.mesh;
    const mKeys = ["min_spacing_mm", "cvt_iterations", "max_turning_angle_rad", "gather_refinement"];
    if (!m || typeof m !== "object" || Array.isArray(m) || Object.keys(m).some(k => !mKeys.includes(k))) {
      throw Error("Adaptive mesh options contain an unknown field.");
    }
    const mesh = {};
    if (m.min_spacing_mm !== undefined) {
      if (typeof m.min_spacing_mm !== "number" || !Number.isFinite(m.min_spacing_mm) || m.min_spacing_mm <= 0 ||
          m.min_spacing_mm > maxSpacing || maxSpacing / m.min_spacing_mm > 8) {
        throw Error(`Adaptive mesh min_spacing_mm must be positive, at most ${maxSpacing} mm, and at most an 8x refinement.`);
      }
      mesh.min_spacing_mm = m.min_spacing_mm;
    }
    if (m.cvt_iterations !== undefined) {
      if (!Number.isSafeInteger(m.cvt_iterations) || m.cvt_iterations < 0 || m.cvt_iterations > 32) {
        throw Error("Adaptive mesh cvt_iterations must be a whole number in 0–32.");
      }
      if (m.cvt_iterations > 0) mesh.cvt_iterations = m.cvt_iterations;
    }
    if (m.max_turning_angle_rad !== undefined) {
      if (typeof m.max_turning_angle_rad !== "number" || !Number.isFinite(m.max_turning_angle_rad) || m.max_turning_angle_rad < 0.05 || m.max_turning_angle_rad > Math.PI) {
        throw Error("Mesh max_turning_angle_rad must be in [0.05, π].");
      }
      if (mesh.min_spacing_mm === undefined && m.max_turning_angle_rad !== 0.12) {
        throw Error("Mesh max_turning_angle_rad requires min_spacing_mm.");
      }
      if (m.max_turning_angle_rad !== 0.12) mesh.max_turning_angle_rad = m.max_turning_angle_rad;
    }
    if (m.gather_refinement !== undefined) {
      if (typeof m.gather_refinement !== "number" || !Number.isFinite(m.gather_refinement) || m.gather_refinement < 1 || m.gather_refinement > 8) {
        throw Error("Mesh gather_refinement must be in [1, 8].");
      }
      if (mesh.min_spacing_mm === undefined && m.gather_refinement !== 2) {
        throw Error("Mesh gather_refinement requires min_spacing_mm.");
      }
      if (m.gather_refinement !== 2) mesh.gather_refinement = m.gather_refinement;
    }
    if (Object.keys(mesh).length > 0) out.mesh = mesh;
  }
  if (settings.construction !== undefined) {
    const c = settings.construction;
    const cKeys = ["hem_width_mm", "hem_mass_multiplier", "hem_bending_multiplier", "seam_width_mm", "seam_mass_multiplier", "seam_bending_multiplier"];
    if (!c || typeof c !== "object" || Array.isArray(c) || Object.keys(c).length !== 6 ||
        Object.keys(c).some(k => !cKeys.includes(k)) || cKeys.some(k => typeof c[k] !== "number" || !Number.isFinite(c[k])) ||
        c.hem_width_mm < 0 || c.hem_width_mm > 200 || c.seam_width_mm < 0 || c.seam_width_mm > 100 ||
        c.hem_mass_multiplier < 1 || c.hem_mass_multiplier > 10 || c.seam_mass_multiplier < 1 || c.seam_mass_multiplier > 10 ||
        c.hem_bending_multiplier < 1 || c.hem_bending_multiplier > 32 || c.seam_bending_multiplier < 1 || c.seam_bending_multiplier > 32 ||
        ((c.hem_mass_multiplier > 1 || c.hem_bending_multiplier > 1) && c.hem_width_mm <= 0) ||
        (c.hem_width_mm > 0 && c.hem_mass_multiplier === 1 && c.hem_bending_multiplier === 1) ||
        (c.seam_mass_multiplier > 1 && c.seam_width_mm <= 0) ||
        (c.seam_width_mm > 0 && c.seam_mass_multiplier === 1 && c.seam_bending_multiplier === 1)) {
      throw Error("Construction mechanics widths or multipliers are out of range.");
    }
    if (c.hem_mass_multiplier > 1 || c.hem_bending_multiplier > 1 || c.seam_mass_multiplier > 1 || c.seam_bending_multiplier > 1) {
      out.construction = {
        hem_width_mm: c.hem_width_mm, hem_mass_multiplier: c.hem_mass_multiplier, hem_bending_multiplier: c.hem_bending_multiplier,
        seam_width_mm: c.seam_width_mm, seam_mass_multiplier: c.seam_mass_multiplier, seam_bending_multiplier: c.seam_bending_multiplier,
      };
    }
  }
  if (settings.start_self_repulsion !== undefined) {
    const r = settings.start_self_repulsion;
    const rKeys = ["min_separation_m", "stiffness", "period", "max_candidate_checks"];
    if (!r || typeof r !== "object" || Array.isArray(r) ||
        Object.keys(r).some(k => !rKeys.includes(k)) ||
        typeof r.min_separation_m !== "number" || !Number.isFinite(r.min_separation_m) || r.min_separation_m <= 0 || r.min_separation_m > 0.1 ||
        typeof r.stiffness !== "number" || !Number.isFinite(r.stiffness) || r.stiffness <= 0 || r.stiffness > 1 ||
        !Number.isSafeInteger(r.period) || r.period < 1 || r.period > 25) {
      throw Error("Start self-repulsion requires min_separation_m in (0, 0.1] m, stiffness in (0, 1], and period in 1–25.");
    }
    const outRep = { min_separation_m: r.min_separation_m, stiffness: r.stiffness, period: r.period };
    if (Object.hasOwn(r, "max_candidate_checks")) {
      if (!Number.isSafeInteger(r.max_candidate_checks) || r.max_candidate_checks < 1 || r.max_candidate_checks > 128000000) {
        throw Error("Start self-repulsion max_candidate_checks must be an integer in 1–128000000.");
      }
      if (r.max_candidate_checks !== 32000000) outRep.max_candidate_checks = r.max_candidate_checks;
    }
    out.start_self_repulsion = outRep;
  }
  return out;
}
function reqRealismNum(id, label) {
  const raw = $(id).value.trim();
  if (!raw) throw Error(`Supply ${label}.`);
  return Number(raw);
}
function readRealismControls(prefix, maxSpacing = 12) {
  const raw = {};
  const bm = $(prefix + "BendingModel").value;
  if (bm !== "quadratic") raw.bending_model = bm;
  const cm = $(prefix + "CompressionModel").value;
  if (cm !== "axis_aligned") raw.compression_model = cm;
  const rm = reqRealismNum(prefix + "RayleighMembraneS", "Rayleigh membrane damping (s)");
  const rb = reqRealismNum(prefix + "RayleighBendingS", "Rayleigh bending damping (s)");
  if ($(prefix + "AirDrag").checked || rm !== 0 || rb !== 0) {
    raw.damping = {
      ...($(prefix + "AirDrag").checked ? {
        air_drag: {
          ...DEFAULT_AIR_DRAG,
          air_velocity_m_s: [
            reqRealismNum(prefix + "AirWindX", "ambient wind X (m/s)"),
            reqRealismNum(prefix + "AirWindY", "ambient wind Y (m/s)"),
            reqRealismNum(prefix + "AirWindZ", "ambient wind Z (m/s)"),
          ],
        },
      } : {}),
      ...(rm !== 0 ? { rayleigh_membrane_s: rm } : {}),
      ...(rb !== 0 ? { rayleigh_bending_s: rb } : {}),
    };
  }
  if ($(prefix + "AdaptiveBarrier").checked) raw.adaptive_barrier = { ...DEFAULT_ADAPTIVE_BARRIER };
  if ($(prefix + "StickSlip").checked) {
    raw.stick_slip = {
      mu_s: reqRealismNum(prefix + "StickSlipMus", "static friction μs"),
      mu_k: reqRealismNum(prefix + "StickSlipMuk", "kinetic friction μk"),
      transition_v_m_s: reqRealismNum(prefix + "StickSlipV", "stick-slip transition speed"),
    };
  }
  if ($(prefix + "SelfStickSlip").checked) {
    raw.self_stick_slip = {
      mu_s: reqRealismNum(prefix + "SelfStickSlipMus", "self static friction μs"),
      mu_k: reqRealismNum(prefix + "SelfStickSlipMuk", "self kinetic friction μk"),
      transition_v_m_s: reqRealismNum(prefix + "SelfStickSlipV", "self stick-slip transition speed"),
    };
  }
  if ($(prefix + "AdaptiveMesh").checked) {
    const minRaw = $(prefix + "MeshMinMm").value.trim();
    const cvt = reqRealismNum(prefix + "MeshCvt", "adaptive mesh CVT iterations");
    if (!minRaw && cvt === 0) {
      throw Error("Supply adaptive mesh minimum spacing (mm) or positive CVT iterations.");
    }
    const turnRaw = $(prefix + "MeshTurnRad").value.trim();
    const gatherRaw = $(prefix + "MeshGather").value.trim();
    raw.mesh = {
      ...(turnRaw ? { max_turning_angle_rad: Number(turnRaw) } : {}),
      ...(gatherRaw ? { gather_refinement: Number(gatherRaw) } : {}),
      ...(minRaw ? { min_spacing_mm: Number(minRaw) } : {}),
      cvt_iterations: cvt,
    };
  }
  if ($(prefix + "Construction").checked) {
    raw.construction = {
      hem_width_mm: reqRealismNum(prefix + "HemWidthMm", "hem band width (mm)"),
      hem_mass_multiplier: reqRealismNum(prefix + "HemMassMult", "hem mass multiplier"),
      hem_bending_multiplier: reqRealismNum(prefix + "HemBendMult", "hem bending multiplier"),
      seam_width_mm: reqRealismNum(prefix + "SeamWidthMm", "seam allowance width (mm)"),
      seam_mass_multiplier: reqRealismNum(prefix + "SeamMassMult", "seam mass multiplier"),
      seam_bending_multiplier: reqRealismNum(prefix + "SeamBendMult", "seam bending multiplier"),
    };
  }
  if ($(prefix + "StartRepulsion").checked) {
    raw.start_self_repulsion = {
      min_separation_m: reqRealismNum(prefix + "RepulsionMm", "start self-repulsion clearance (mm)") * 1e-3,
      stiffness: reqRealismNum(prefix + "RepulsionStiffness", "start self-repulsion stiffness"),
      period: reqRealismNum(prefix + "RepulsionPeriod", "start self-repulsion period"),
      max_candidate_checks: reqRealismNum(prefix + "RepulsionMaxChecks", "start self-repulsion max candidate checks"),
    };
  }
  return checkedRealismOptions(raw, maxSpacing);
}
function setRealismOptions(settings) {
  const r = checkedRealismOptions(settings);
  $("drapeBendingModel").value = r.bending_model ?? "quadratic";
  $("drapeCompressionModel").value = r.compression_model ?? "axis_aligned";
  $("drapeAirDrag").checked = r.damping?.air_drag !== undefined;
  const airWind = r.damping?.air_drag?.air_velocity_m_s;
  $("drapeAirWindX").value = String(airWind ? airWind[0] : 0);
  $("drapeAirWindY").value = String(airWind ? airWind[1] : 0);
  $("drapeAirWindZ").value = String(airWind ? airWind[2] : 0);
  $("drapeRayleighMembraneS").value = String(r.damping?.rayleigh_membrane_s ?? 0);
  $("drapeRayleighBendingS").value = String(r.damping?.rayleigh_bending_s ?? 0);
  $("drapeAdaptiveBarrier").checked = r.adaptive_barrier !== undefined;
  $("drapeStickSlip").checked = r.stick_slip !== undefined;
  $("drapeStickSlipMus").value = String(r.stick_slip?.mu_s ?? 0.5);
  $("drapeStickSlipMuk").value = String(r.stick_slip?.mu_k ?? 0.3);
  $("drapeStickSlipV").value = String(r.stick_slip?.transition_v_m_s ?? 0.02);
  $("drapeSelfStickSlip").checked = r.self_stick_slip !== undefined;
  $("drapeSelfStickSlipMus").value = String(r.self_stick_slip?.mu_s ?? 0.45);
  $("drapeSelfStickSlipMuk").value = String(r.self_stick_slip?.mu_k ?? 0.25);
  $("drapeSelfStickSlipV").value = String(r.self_stick_slip?.transition_v_m_s ?? 0.02);
  $("drapeAdaptiveMesh").checked = r.mesh !== undefined;
  $("drapeMeshMinMm").value = r.mesh !== undefined ? (r.mesh.min_spacing_mm !== undefined ? String(r.mesh.min_spacing_mm) : "") : "6";
  $("drapeMeshCvt").value = String(r.mesh !== undefined ? (r.mesh.cvt_iterations ?? 0) : 6);
  $("drapeMeshTurnRad").value = r.mesh?.max_turning_angle_rad === undefined ? "" : String(r.mesh.max_turning_angle_rad);
  $("drapeMeshGather").value = r.mesh?.gather_refinement === undefined ? "" : String(r.mesh.gather_refinement);
  $("drapeConstruction").checked = r.construction !== undefined;
  $("drapeHemWidthMm").value = String(r.construction?.hem_width_mm ?? 20);
  $("drapeHemMassMult").value = String(r.construction?.hem_mass_multiplier ?? 2.5);
  $("drapeHemBendMult").value = String(r.construction?.hem_bending_multiplier ?? 5);
  $("drapeSeamWidthMm").value = String(r.construction?.seam_width_mm ?? 10);
  $("drapeSeamMassMult").value = String(r.construction?.seam_mass_multiplier ?? 2);
  $("drapeSeamBendMult").value = String(r.construction?.seam_bending_multiplier ?? 3);
  $("drapeStartRepulsion").checked = r.start_self_repulsion !== undefined;
  $("drapeRepulsionMm").value = String(r.start_self_repulsion ? r.start_self_repulsion.min_separation_m * 1e3 : 4);
  $("drapeRepulsionStiffness").value = String(r.start_self_repulsion?.stiffness ?? 0.5);
  $("drapeRepulsionPeriod").value = String(r.start_self_repulsion?.period ?? 5);
  $("drapeRepulsionMaxChecks").value = String(r.start_self_repulsion?.max_candidate_checks ?? 32000000);
}
function checkedArmPose(value) {
  if (value === undefined) return undefined;
  const keys = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value) : null;
  if (!keys || keys.length !== 2 || !Object.hasOwn(value, "left_abduction_deg") || !Object.hasOwn(value, "right_abduction_deg") ||
      [value.left_abduction_deg, value.right_abduction_deg].some(angle => !Number.isFinite(angle) || angle < 0 || angle > 180)) {
    throw Error("Independent arm pose needs only finite left_abduction_deg and right_abduction_deg from 0 to 180 degrees.");
  }
  return { left_abduction_deg: value.left_abduction_deg, right_abduction_deg: value.right_abduction_deg };
}
function drapeArmPose() {
  if (!$("drapeIndependentArms").checked) return undefined;
  const left = $("drapeArmLeft").value.trim(), right = $("drapeArmRight").value.trim();
  if (!left || !right) throw Error("Supply both independent arm angles from 0 to 180 degrees.");
  return checkedArmPose({ left_abduction_deg: Number(left), right_abduction_deg: Number(right) });
}
function armPoseControls() {
  const enabled = $("drapeIndependentArms").checked;
  $("drapeArmPoseFields").hidden = !enabled;
  for (const id of ["drapeArmLeft", "drapeArmRight"]) $(id).disabled = !enabled;
  $("bodyArmDeg").disabled = enabled;
}
function setArmPose(value) {
  const arms = checkedArmPose(value);
  $("drapeIndependentArms").checked = arms !== undefined;
  $("drapeArmLeft").value = String(arms?.left_abduction_deg ?? 35);
  $("drapeArmRight").value = String(arms?.right_abduction_deg ?? 35);
  armPoseControls();
}
function checkedThumbPose(value) {
  if (value === undefined) return undefined;
  const keys = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value) : null;
  if (!keys || keys.length !== 2 || !Object.hasOwn(value, "left_rotation_vector_rad") || !Object.hasOwn(value, "right_rotation_vector_rad")) {
    throw Error("Thumb pose must be an object with only left_rotation_vector_rad and right_rotation_vector_rad.");
  }
  const out = {};
  for (const key of ["left_rotation_vector_rad", "right_rotation_vector_rad"]) {
    const vec = value[key];
    if (!Array.isArray(vec) || vec.length !== 3 || vec.some(v => typeof v !== "number" || !Number.isFinite(v))) {
      throw Error("Each thumb rotation vector must contain 3 finite radian numbers.");
    }
    const scale = Math.max(Math.abs(vec[0]), Math.abs(vec[1]), Math.abs(vec[2]));
    const angle = scale === 0 ? 0 : scale * Math.sqrt((vec[0] / scale) ** 2 + (vec[1] / scale) ** 2 + (vec[2] / scale) ** 2);
    if (angle > Math.PI) {
      throw Error(`Thumb rotation magnitude ${angle} exceeds π radians.`);
    }
    out[key] = [vec[0], vec[1], vec[2]];
  }
  return out;
}
function drapeThumbPose() {
  const raw = $("drapeThumbPose").value.trim();
  if (!raw) return undefined;
  let parsed;
  try { parsed = JSON.parse(raw); }
  catch { throw Error("Thumb pose must be valid JSON with left_rotation_vector_rad and right_rotation_vector_rad."); }
  return checkedThumbPose(parsed);
}
function setThumbPose(value) {
  const tp = checkedThumbPose(value);
  $("drapeThumbPose").value = tp !== undefined ? JSON.stringify(tp) : "";
}
function drapeHipAngle() {
  const value = $("drapeHipDeg").value.trim();
  const angle = Number(value);
  if (!value || !Number.isFinite(angle) || Math.abs(angle) > 180)
    throw Error("Supply a hip angle per leg from −180 to 180 degrees.");
  return angle;
}
function drapeArmAngle() {
  const angle = $("bodyArmDeg").value.trim();
  if (!angle || !Number.isFinite(Number(angle)) || Number(angle) < 0 || Number(angle) > 180) {
    throw Error("Supply a finite drape arm angle from 0 to 180 degrees.");
  }
  return Number(angle);
}
async function measurementInput(msg) {
  if (photoTransfer) throw Error("Finish the photo return or clear additional measurements before checking.");
  if (photoProblem) throw Error(photoProblem);
  const files = Array.from($("supplementalFiles").files || []);
  if (photoEvidence) files.unshift(photoEvidence);
  if (files.length && !$("supplementalConsent").checked) throw Error("Confirm that every added file describes this same wearer.");
  if (files.length > 8 || files.reduce((sum, f) => sum + f.size, 0) > 16 * 1024 * 1024) {
    throw Error("Choose at most 8 additional measurement files, 16 MiB combined.");
  }
  const primary = await read("measurements");
  if (files.length) {
    const sources = []; let bytes = 0;
    for (const f of files) {
      const buffer = await f.arrayBuffer(); bytes += buffer.byteLength;
      if (bytes > 16 * 1024 * 1024) throw Error("Additional measurements exceed 16 MiB.");
      const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(buffer);
      JSON.parse(raw); sources.push(raw);
    }
    msg.measurementSources = JSON.stringify(sources); msg.measurementConsent = true;
  }
  return primary;
}
function section3Pose() {
  const angle = drapeArmAngle();
  const hip = drapeHipAngle();
  const fraction = $("drapeLegFraction").value.trim(), skinning = $("drapeSkinning").value;
  const handCollider = $("drapeHands").value;
  const footCollider = $("drapeFeet")?.value ?? "convex";
  const handPose = $("drapeHandPose")?.value ?? "open";
  if (!["lbs", "dqs"].includes(skinning)) throw Error("Choose lbs or dqs skinning.");
  if (!["convex", "wrist", "palm", "knuckle", "full"].includes(handCollider)) throw Error("Choose convex, wrist, palm, knuckle or full hand collider.");
  if (!["convex", "ankle"].includes(footCollider)) throw Error("Choose convex or ankle foot collider.");
  if (!["open", "tucked"].includes(handPose)) throw Error("Choose open or tucked hand pose.");
  const thumbPose = drapeThumbPose();
  const armPose = drapeArmPose();
  const pose = { arm_abduction_deg: angle, legs: $("drapeLegs").value, leg_fraction: Number(fraction),
    ...(hip !== 0 ? { hip_abduction_deg: hip } : {}),
    ...(armPose !== undefined ? { arm_pose: armPose } : {}),
    ...(skinning !== "lbs" ? { skinning } : {}),
    ...(handCollider !== "wrist" ? { hand_collider: handCollider } : {}),
    ...(footCollider !== "ankle" ? { foot_collider: footCollider } : {}),
    ...(handPose !== "open" ? { hand_pose: handPose } : {}),
    ...(thumbPose !== undefined ? { thumb_pose: thumbPose } : {}) };
  if (!fraction || !["standing", "seated", "squat"].includes(pose.legs) ||
      !Number.isFinite(pose.leg_fraction) || pose.leg_fraction < 0 || pose.leg_fraction > 1) {
    throw Error("Choose standing, seated or squat legs and a finite leg fraction from 0 to 1.");
  }
  return pose;
}
async function studyBodyInput(msg) {
  const mode = studyBodyMode();
  if (mode === "measurements") return measurementInput(msg);
  if (mode === "preview") {
    const pose = section3Pose();
    const measurements = await measurementInput(msg);
    if (msg.measurementSources !== undefined) { msg.measurementPrimary = measurements; msg.measurementPose = pose; }
    return '{"schema":"ftx-scenario-body/1","measurements":' + measurements + ',' + JSON.stringify(pose).slice(1);
  }
  if (mode === "request") return read("scenarioBody");
  if (mode !== "accepted") throw Error("Choose a supported study body source.");
  if (!has("bodyFitFile")) throw Error("Choose an accepted body-fit report for the selected study body source.");
  if (!$("bodyFitConsent").checked) throw Error("Associate the accepted fit with this wearer before running body-dependent studies.");
  const pose = section3Pose(), angle = pose.arm_abduction_deg, fit = await read("bodyFitFile");
  const extra = {
    ...(pose.arm_pose ? { arm_pose: pose.arm_pose } : {}),
    ...(pose.legs !== "standing" ? { legs: pose.legs } : {}),
    ...(pose.leg_fraction !== 1 ? { leg_fraction: pose.leg_fraction } : {}),
    ...(pose.hip_abduction_deg !== undefined ? { hip_abduction_deg: pose.hip_abduction_deg } : {}),
    ...(pose.skinning ? { skinning: pose.skinning } : {}),
    ...(pose.hand_collider ? { hand_collider: pose.hand_collider } : {}),
    ...(pose.foot_collider ? { foot_collider: pose.foot_collider } : {}),
    ...(pose.hand_pose ? { hand_pose: pose.hand_pose } : {}),
    ...(pose.thumb_pose ? { thumb_pose: pose.thumb_pose } : {}),
  };
  const hasExtra = Object.keys(extra).length > 0;
  const measurements = has("measurements") ? await measurementInput(msg) : "{}";
  if (!has("measurements") && (photoEvidence || photoTransfer || photoProblem || $("supplementalFiles").files.length)) throw Error("Choose primary measurements before adding evidence.");
  if (msg.measurementSources !== undefined) {
    msg.measurementPrimary = measurements; msg.measurementAcceptedFit = fit; msg.measurementArmDeg = angle;
    if (hasExtra) msg.measurementAcceptedPose = extra;
  }
  // The existing Rust request is the authority. Embed validated source text without rounding its numbers.
  return '{"schema":"ftx-scenario-body/1","measurements":' + measurements +
    ',"accepted_body_fit":' + fit + ',"arm_abduction_deg":' + angle +
    (hasExtra ? ',' + JSON.stringify(extra).slice(1) : '}');
}
async function readGarmentcode(id) {
  const f = $(id).files[0]; if (!f) throw Error(`Choose ${id} first.`);
  if (f.size > 4 * 1024 * 1024) throw Error("Each GarmentCode input is limited to 4 MiB.");
  const bytes = await f.arrayBuffer();
  if (bytes.byteLength > 4 * 1024 * 1024) throw Error("Each GarmentCode input is limited to 4 MiB.");
  let raw;
  try { raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { throw Error(`${id} must be valid UTF-8; no replacement characters were substituted.`); }
  // Preserve every valid source byte. Retaining a BOM also preserves the native JSON refusal.
  JSON.parse(raw);
  return raw;
}
function circularArcAnnotations() {
  if (!$("garmentcodeArcs").checked) return undefined;
  const positive = (id, label) => {
    const raw = $(id).value.trim(), value = Number(raw);
    if (!raw || !Number.isFinite(value) || value <= 0) throw Error(`Supply a positive finite ${label} in millimetres.`);
    return value;
  };
  return text({ schema: "fabric-garmentcode-annotations/1", circular_arcs: {
    model: "bounded_chord_polylines/1",
    max_sagitta_mm: positive("garmentcodeArcSagitta", "circular-arc distance tolerance"),
    max_length_error_mm: positive("garmentcodeArcLength", "circular-edge length tolerance"),
  } }) + "\n";
}
function changes() {
  const pieces = [...pieceChanges].map(([id, selection]) => `${JSON.stringify(id)}:${selection}`).join(",");
  const interfaces = interfaceChange === null ? "" : `,"interfaces":${interfaceChange}`;
  const elastic = elasticChange === null ? "" : `,"elastic_casings":${elasticChange}`;
  return `{"schema":"ftx-material-bindings/1","default":${defaultChange || "null"},"pieces":{${pieces}}${interfaces}${elastic}}`;
}
function edits() { $("edits").textContent = text(JSON.parse(changes())); }
function studyNeedsTarget() { return studyCandidates.some(candidate => Object.hasOwn(candidate, "selection")); }
function hasStudySelection(raw) {
  const selection = JSON.parse(raw);
  return studyCandidates.some(candidate => {
    if (!Object.hasOwn(candidate, "selection")) return false;
    if (candidate.selection === raw) return true;
    const current = JSON.parse(candidate.selection);
    return typeof selection.expected_sha256 === "string" && selection.id === current.id &&
      selection.expected_sha256 === current.expected_sha256;
  });
}
function addStudySelection(selection, suggestedKey = "") {
  if (!source) throw Error("Load the original pattern before adding comparison materials.");
  if (studyCandidates.length >= 7) throw Error("Keep at most seven material choices plus the original baseline.");
  if (hasStudySelection(selection)) throw Error("This exact frozen material is already in the shortlist.");
  let key = suggestedKey;
  if (typeof key !== "string" || !key.trim() || key === "baseline" || new Blob([key]).size > 128 || studyCandidates.some(candidate => candidate.key === key)) {
    do { key = `material-${++studyCandidateSequence}`; } while (studyCandidates.some(candidate => candidate.key === key));
  }
  studyCandidates.push({ key, selection }); $("studyMode").value = "guided";
  showStudyCandidates(); invalidate(["study", "scenario"], true);
}
function guidedScreenInput(attributes = guidedScreenAttributes) {
  return { query: $("guidedScreenQuery").value, forms: $("guidedScreenForm").value ? [$("guidedScreenForm").value] : [],
    basis: $("guidedScreenBasis").value, allowCatalogEstimates: $("guidedScreenEstimates").checked,
    allowMixedProtocols: $("guidedScreenMixed").checked,
    requiredCapabilities: [["guidedScreenMechanics", "mechanics"], ["guidedScreenSteady", "steady_conduction"],
      ["guidedScreenThermal", "transient_thermal"]].filter(([id]) => $(id).checked).map(([, capability]) => capability),
    attributes };
}
function showGuidedScreenAttributes() {
  const parent = $("guidedScreenAttributes"); parent.replaceChildren();
  for (const [index, attribute] of guidedScreenAttributes.entries()) {
    const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
    row.className = "study-choice";
    label.textContent = `${attribute.key} (${attribute.unit}): ` +
      `${attribute.minimum ?? "no minimum"} to ${attribute.maximum ?? "no maximum"}` +
      (attribute.direction ? `; ${attribute.direction}` : "") +
      (attribute.method ? `; exact method ${attribute.method}` : "") +
      (attribute.conditions ? `; conditions ${attribute.conditions}` : "");
    remove.type = "button"; remove.textContent = `Remove property ${index + 1}`;
    remove.onclick = () => {
      const current = guidedScreenAttributes.indexOf(attribute); if (current < 0) return;
      guidedScreenAttributes.splice(current, 1); showGuidedScreenAttributes();
      if (guidedScreenMode()) invalidate(["screen"], true); else controls();
    };
    row.append(label, remove); parent.append(row);
  }
  $("guidedScreenAttributeCount").textContent = `${guidedScreenAttributes.length} property rules added. Only added rules run.`;
}
function addGuidedScreenAttribute() {
  try {
    const property = $("guidedScreenProperty").value;
    const row = { key: property === "custom" ? $("guidedScreenKey").value : property, unit: $("guidedScreenUnit").value };
    for (const [id, key] of [["guidedScreenMinimum", "minimum"], ["guidedScreenMaximum", "maximum"]]) {
      if ($(id).validity?.badInput) throw Error("Correct the incomplete property limit before adding this rule.");
      const raw = $(id).value.trim();
      if (raw) { if (!Number.isFinite(Number(raw))) throw Error("Property limits must be finite numbers."); row[key] = Number(raw); }
    }
    if ($("guidedScreenDirection").value) row.direction = $("guidedScreenDirection").value;
    if ($("guidedScreenMethod").value !== "") row.method = $("guidedScreenMethod").value;
    if ($("guidedScreenConditions").value !== "") row.conditions = $("guidedScreenConditions").value;
    const attributes = [...guidedScreenAttributes, row];
    // Validate the draft independently of the still-unselected run basis.
    buildMaterialScreenRequest({ ...guidedScreenInput(attributes), basis: $("guidedScreenBasis").value || "nominal" });
    guidedScreenAttributes.push(row); showGuidedScreenAttributes();
    if (guidedScreenMode()) invalidate(["screen"], true); else controls();
  } catch (e) { error(String(e.message || e)); }
}
function showStudyCandidates() {
  const parent = $("studyCandidates"); parent.replaceChildren();
  for (const candidate of studyCandidates) {
    const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
    row.className = "study-choice";
    const configuration = Object.hasOwn(candidate, "changes") ? JSON.parse(candidate.changes) : null;
    if (configuration) {
      const assignments = [configuration.default ? `default: ${configuration.default.id}` : "original default",
        ...Object.entries(configuration.pieces || {}).map(([id, selection]) => `${id}: ${selection.id}`),
        ...Object.entries(configuration.elastic_casings || {}).map(([id, selection]) => `band ${id}: ${selection.id}`)];
      const interfaces = configuration.interfaces == null ? "original interfaces" :
        configuration.interfaces.length ? `${configuration.interfaces.length} supplied contact pairs` : "all original interfaces removed";
      label.textContent = `${candidate.key}: saved configuration; ${assignments.slice(0,6).join("; ")}` +
        (assignments.length > 6 ? `; ${assignments.length - 6} more assignments` : "") + `; ${interfaces}`;
    } else {
      const selection = JSON.parse(candidate.selection); // Display only; retained strings remain the input authority.
      label.textContent = `${candidate.key}: ${selection.id} (${selection.allow_estimates ? "estimates explicitly admitted" : "estimates disabled"})`;
    }
    remove.type = "button"; remove.textContent = `Remove ${candidate.key}`;
    remove.onclick = () => {
      const index = studyCandidates.indexOf(candidate);
      if (index < 0) return;
      studyCandidates.splice(index, 1); showStudyCandidates();
      if (guidedStudyMode()) invalidate(["study", "scenario"], true); else controls();
    };
    row.append(label, remove); parent.append(row);
    if (configuration) detail(parent, `Saved assignments, bands and interface evidence: ${candidate.key}`, configuration);
  }
  $("studyCandidateCount").textContent = studyCandidates.length ?
    `${studyCandidates.length} saved alternative${studyCandidates.length === 1 ? "" : "s"} plus the original baseline; limit seven. Single materials use the shared target; configurations retain their own assignments.` :
    "No alternative materials added. Linked alterations can use the original pattern's materials. To compare materials, inspect one in section 1 or save a configuration from section 2.";
  refreshGuidedDesignMaterials();
}
function guidedDesignMaterialSource(key) {
  if (key === "baseline") return sourceText;
  const candidate = studyCandidates.find(candidate => candidate.key === key);
  return candidate?.changes ?? candidate?.selection ?? null;
}
function refreshGuidedDesignMaterials() {
  const select = $("guidedDesignMaterial"), retained = select.value;
  if (guidedDesignNomination && guidedDesignMaterialSource(guidedDesignNomination.key) !== guidedDesignNomination.source) {
    guidedDesignNomination.invalidated = true;
  }
  const choices = [["", "Choose an explicit material"], ["baseline", "Original pattern materials (baseline)"],
    ...studyCandidates.map(candidate => [candidate.key, candidate.key])];
  select.replaceChildren();
  for (const [key, label] of choices) {
    const option = document.createElement("option"); option.value = key; option.textContent = label; select.append(option);
  }
  select.value = guidedDesignNomination?.invalidated ? "" : retained;
  $("guidedDesignMaterialStatus").textContent = guidedDesignNomination?.invalidated ?
    `The nominated source for ${guidedDesignNomination.key} was removed or changed. Choose a current material explicitly, even if that name has been reused.` : "";
  $("guidedDesignMaterialStatus").hidden = !guidedDesignNomination?.invalidated;
  for (const [key, nomination] of guidedDesignNominations) {
    if (guidedDesignMaterialSource(key) !== nomination.source) nomination.invalidated = true;
  }
  const several = $("guidedDesignMaterials"); several.replaceChildren();
  for (const [key, label] of choices.slice(1)) {
    const option = document.createElement("option"), nomination = guidedDesignNominations.get(key);
    option.value = key; option.textContent = label; option.selected = !!nomination && !nomination.invalidated;
    several.append(option);
  }
  const invalid = [...guidedDesignNominations].filter(([, nomination]) => nomination.invalidated).map(([key]) => key);
  $("guidedDesignMaterialsStatus").textContent = invalid.length ?
    `Guidance sources were removed or changed: ${invalid.join(", ")}. Review and explicitly select the current materials again.` : "";
  $("guidedDesignMaterialsStatus").hidden = !invalid.length;
}
function scenarioSourceFile() {
  return roundFiles.has("scenarioRequest") ? roundFiles.get("scenarioRequest") : $("scenarioRequest").files[0];
}
function currentGuidedScenarioCases() {
  return guidedMatrixMode() ? { original: guidedScenarioDraftSource, keys: guidedScenarioDrafts.map(item => item.key) } : guidedScenarioCases;
}
function scenarioSourceIdentity() { return guidedMatrixMode() ? guidedScenarioDraftSource : scenarioSourceFile(); }
function refreshGuidedDesignCases() {
  const cases = currentGuidedScenarioCases();
  if (guidedDesignCaseNomination && (!guidedScenarioMode() || guidedMatrixMode()) &&
    guidedDesignCaseNomination.source !== scenarioSourceIdentity()) guidedDesignCaseNomination.invalidated = true;
  const select = $("guidedDesignCase"); select.replaceChildren();
  for (const key of ["", ...(cases?.keys || [])]) {
    const option = document.createElement("option"); option.value = key;
    option.textContent = key || "Choose an explicit named case"; select.append(option);
  }
  select.value = guidedDesignCaseNomination && !guidedDesignCaseNomination.invalidated ? guidedDesignCaseNomination.key : "";
  $("guidedDesignCaseStatus").textContent = cases?.problem ||
    (guidedDesignCaseNomination?.invalidated ? "The scenario source changed. Choose a current case explicitly, even if its name is unchanged." :
      cases?.keys?.length ? "Discovery follows the selected case's comparison policy. Every case must still admit each trial." :
        guidedMatrixMode() ? "Save at least one named case below to choose it for guidance." :
          cases ? "This is a single scenario; a named guidance case is not needed." : "Load a named scenario matrix below to choose a case.");
}
async function loadGuidedScenarioCases() {
  const generation = ++guidedScenarioCasesRead, original = scenarioSourceFile();
  guidedScenarioCases = null;
  if (guidedDesignCaseNomination) guidedDesignCaseNomination.invalidated = true;
  refreshGuidedDesignCases();
  if (!original) { controls(); return; }
  $("guidedDesignCaseStatus").textContent = "Reading the named scenario cases…";
  controls();
  try {
    const request = await read("scenarioRequest"), value = JSON.parse(request);
    if (generation !== guidedScenarioCasesRead || original !== scenarioSourceFile()) return;
    let keys = [];
    if (value?.schema === "ftx-drape-scenario-matrix/1") {
      if (!Array.isArray(value.cases) || value.cases.length < 1 || value.cases.length > 8 ||
        value.cases.some(item => typeof item?.key !== "string" || !item.key.trim() || new Blob([item.key]).size > 128)) {
        throw Error("A named matrix needs 1–8 cases with nonempty names of at most 128 UTF-8 bytes.");
      }
      keys = value.cases.map(item => item.key);
      if (new Set(keys).size !== keys.length) throw Error("Named scenario cases must have unique names.");
    } else if (value?.schema !== "ftx-drape-scenario/1") {
      throw Error("Choose an ordinary scenario or named scenario matrix.");
    }
    guidedScenarioCases = { original, keys };
  } catch (e) {
    if (generation !== guidedScenarioCasesRead || original !== scenarioSourceFile()) return;
    guidedScenarioCases = { original, keys: [], problem: String(e.message || e) };
  }
  refreshGuidedDesignCases(); controls();
}
function changedGuidedRegionalObjectives() {
  if (guidedStudyMode()) invalidate(["study", "scenario",
    ...($("guidedScenarioPolicySource").value === "snapshot" ? ["scenarioDraft"] : [])], true);
  else controls();
}
function showGuidedRegionalObjectives() {
  const parent = $("guidedRegionalObjectives"); parent.replaceChildren(); guidedRegionalObjectiveButtons.length = 0;
  for (const [key, objective] of guidedRegionalObjectives) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${objective.region}: ${objective.metric} (${objective.direction}, nominal)`;
    const current = () => source && guidedStudyMode() && guidedRegionalObjectives.get(key) === objective;
    const edit = document.createElement("button"); edit.type = "button"; edit.textContent = `Edit goal ${objective.region}: ${objective.metric}`;
    edit.onclick = () => {
      if (!current()) return;
      $("guidedRegionalObjectiveName").value = objective.region;
      $("guidedRegionalObjectiveMetric").value = objective.metric;
      $("guidedRegionalObjectiveDirection").value = objective.direction;
      controls();
    };
    const remove = document.createElement("button"); remove.type = "button"; remove.textContent = `Remove goal ${objective.region}: ${objective.metric}`;
    remove.onclick = () => {
      if (!current()) return;
      guidedRegionalObjectives.delete(key); showGuidedRegionalObjectives(); changedGuidedRegionalObjectives();
    };
    row.append(label, edit, remove); parent.append(row); guidedRegionalObjectiveButtons.push(edit, remove);
  }
  $("guidedRegionalObjectivesSummary").textContent = guidedRegionalObjectives.size ?
    `${guidedRegionalObjectives.size} regional goals saved. They count toward the 16 comparison objectives and require the nominal objective basis.` :
    "No regional goals saved. Goal checkboxes above still apply to the whole selected scope.";
}
function saveGuidedRegionalObjective() {
  if (!source || !guidedStudyMode()) return;
  try {
    const region = $("guidedRegionalObjectiveName").value, metric = $("guidedRegionalObjectiveMetric").value;
    const direction = $("guidedRegionalObjectiveDirection").value;
    if (!region.trim() || new Blob([region]).size > 512) throw Error("Enter the exact saved region name, at most 512 UTF-8 bytes.");
    const directional = guidedDirectionalMetrics.some(([, name]) => name === metric);
    const contact = guidedMetrics.some(([id, name]) => id.includes("Contact") && name === metric);
    if (!directional && !contact) throw Error("Choose a regional material-strain or body-contact metric.");
    if (!["minimize", "maximize"].includes(direction)) throw Error("Choose minimize or maximize for the regional goal.");
    const key = JSON.stringify([metric, region]);
    if (!guidedRegionalObjectives.has(key) && guidedRegionalObjectives.size >= 16) throw Error("Choose at most 16 comparison objectives.");
    guidedRegionalObjectives.set(key, { metric, region, direction });
    showGuidedRegionalObjectives(); changedGuidedRegionalObjectives();
  } catch (e) { error(String(e.message || e)); }
}
function changedGuidedRegionalConstraints() {
  if (guidedStudyMode()) invalidate(["study", "scenario",
    ...($("guidedScenarioPolicySource").value === "snapshot" ? ["scenarioDraft"] : [])], true);
  else controls();
}
function showGuidedRegionalConstraints() {
  const parent = $("guidedRegionalConstraints"); parent.replaceChildren(); guidedRegionalConstraintButtons.length = 0;
  for (const [key, constraint] of guidedRegionalConstraints) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${constraint.region}: ${constraint.metric}, nominal` +
      (constraint.minimum == null ? "" : `; minimum ${constraint.minimum}`) +
      (constraint.maximum == null ? "" : `; maximum ${constraint.maximum}`);
    const current = () => source && guidedStudyMode() && guidedRegionalConstraints.get(key) === constraint;
    const edit = document.createElement("button"); edit.type = "button"; edit.textContent = `Edit limit ${constraint.region}: ${constraint.metric}`;
    edit.onclick = () => {
      if (!current()) return;
      $("guidedRegionalName").value = constraint.region; $("guidedRegionalMetric").value = constraint.metric;
      $("guidedRegionalMinimum").value = constraint.minimum == null ? "" : String(constraint.minimum);
      $("guidedRegionalMaximum").value = constraint.maximum == null ? "" : String(constraint.maximum);
      controls();
    };
    const remove = document.createElement("button"); remove.type = "button"; remove.textContent = `Remove limit ${constraint.region}: ${constraint.metric}`;
    remove.onclick = () => {
      if (!current()) return;
      guidedRegionalConstraints.delete(key); showGuidedRegionalConstraints(); changedGuidedRegionalConstraints();
    };
    row.append(label, edit, remove); parent.append(row); guidedRegionalConstraintButtons.push(edit, remove);
  }
  $("guidedRegionalConstraintsSummary").textContent = guidedRegionalConstraints.size ?
    `${guidedRegionalConstraints.size} regional limits saved. They count toward the 64 comparison limits and remain active independently of the goal checkboxes.` :
    "No regional limits saved. Limits without a region above still apply to the whole selected scope.";
}
function saveGuidedRegionalConstraint() {
  if (!source || !guidedStudyMode()) return;
  try {
    const region = $("guidedRegionalName").value, metric = $("guidedRegionalMetric").value;
    if (!region.trim() || new Blob([region]).size > 512) throw Error("Enter the exact saved region name, at most 512 UTF-8 bytes.");
    const directional = guidedDirectionalMetrics.some(([, name]) => name === metric);
    const contact = guidedMetrics.some(([id, name]) => id.includes("Contact") && name === metric);
    if (!directional && !contact) throw Error("Choose a regional material-strain or body-contact metric.");
    const constraint = { metric, region, basis: "nominal" };
    for (const [suffix, key] of [["Minimum", "minimum"], ["Maximum", "maximum"]]) {
      const field = $("guidedRegional" + suffix), raw = field.value.trim();
      if (field.validity?.badInput || (raw && !Number.isFinite(Number(raw)))) throw Error("Regional limits must be finite numbers.");
      if (raw) constraint[key] = Number(raw);
    }
    if (constraint.minimum == null && constraint.maximum == null) throw Error("Supply at least one inclusive regional limit.");
    if (constraint.minimum != null && constraint.maximum != null && constraint.minimum > constraint.maximum) {
      throw Error("The regional minimum must not exceed its maximum.");
    }
    if (contact && (constraint.minimum < 0 || constraint.maximum < 0)) throw Error("Body contact force limits must be nonnegative newtons.");
    const key = JSON.stringify([metric, region]);
    if (!guidedRegionalConstraints.has(key) && guidedRegionalConstraints.size >= 64) throw Error("Choose at most 64 comparison limits.");
    guidedRegionalConstraints.set(key, constraint); showGuidedRegionalConstraints(); changedGuidedRegionalConstraints();
  } catch (e) { error(String(e.message || e)); }
}
function guidedComparisonInput(number, stockMode = guidedStockMode()) {
  if (!["roll", "finite", "job"].includes(stockMode)) throw Error("Choose roll, finite stock or a complete cutting job.");
  const metrics = guidedMetrics.filter(([, , scope]) => guidedStockScope(scope, stockMode));
  for (const [id, metric] of [...metrics, ...guidedDirectionalMetrics]) {
    optionalNumberPresent(`${id}Limit`, `limit for ${metric}`);
  }
  optionalNumberPresent("guidedHeatMinimumLimit", "minimum signed sheet heat");
  for (const id of ["guidedContactResultant", "guidedContactSum", "guidedContactVertex",
    "guidedMotionContactResultant", "guidedMotionContactSum", "guidedMotionContactVertex"]) {
    if ($(`${id}Limit`).value.trim() && number(`${id}Limit`, "body contact force limit in newtons") < 0) {
      throw Error("Body contact force limits must be nonnegative newtons.");
    }
  }
  for (const [id, metric] of guidedTransportMetrics) {
    const signed = metric === "body_coverage_power_w" || metric.startsWith("transient_") ||
      metric === "textile_water_isothermal_heat_removed_j";
    for (const suffix of ["MinimumLimit", "Limit"]) {
      const input = $(`${id}${suffix}`);
      if (input.validity?.badInput) throw Error(`Supply a finite limit for ${metric}.`);
      if (!signed && input.value.trim() && number(`${id}${suffix}`, `limit for ${metric}`) < 0) {
        throw Error("Water and vapor limits must be nonnegative in the displayed units.");
      }
    }
  }
  const objectives = metrics.filter(([id]) => $(`${id}Goal`).checked).map(([id, metric]) => ({ metric,
    direction: id === "guidedHeatPower" ? $("guidedHeatDirection").value : "minimize" }));
  objectives.push(...guidedDirectionalMetrics.filter(([id]) => $(`${id}Goal`).checked)
    .map(([, metric, direction]) => ({ metric, direction })));
  objectives.push(...guidedTransportMetrics.filter(([id]) => $(`${id}Goal`).checked)
    .map(([id, metric]) => ({ metric, direction: $(`${id}Direction`).value })));
  objectives.push(...[...guidedRegionalObjectives.values()].map(objective => ({ ...objective })));
  const limitBasis = $("guidedLimitBasis").value || "inherit";
  if (!["inherit", "nominal", "reported_bounds"].includes(limitBasis)) throw Error("Choose the basis for comparison limits.");
  const constraints = metrics.filter(([id]) => $(`${id}Limit`).value.trim() ||
    (id === "guidedHeatPower" && $("guidedHeatMinimumLimit").value.trim())).map(([id, metric]) => ({
    metric, ...($(`${id}Limit`).value.trim() ? { maximum: number(`${id}Limit`, `maximum for ${metric}`) } : {}),
    ...(id === "guidedHeatPower" && $("guidedHeatMinimumLimit").value.trim() ?
      { minimum: number("guidedHeatMinimumLimit", "minimum signed sheet heat in watts") } : {}),
    ...(limitBasis === "inherit" ? {} : { basis: limitBasis }),
  }));
  constraints.push(...guidedDirectionalMetrics.filter(([id]) => $(`${id}Limit`).value.trim())
    .map(([id, metric, , bound]) => ({ metric, [bound]: number(`${id}Limit`, `${bound} for ${metric}`),
      ...(limitBasis === "inherit" ? {} : { basis: limitBasis }) })));
  constraints.push(...guidedTransportMetrics.filter(([id]) => $(`${id}Limit`).value.trim() || $(`${id}MinimumLimit`).value.trim())
    .map(([id, metric]) => ({ metric,
      ...($(`${id}MinimumLimit`).value.trim() ? { minimum: number(`${id}MinimumLimit`, `minimum for ${metric}`) } : {}),
      ...($(`${id}Limit`).value.trim() ? { maximum: number(`${id}Limit`, `maximum for ${metric}`) } : {}),
      ...(limitBasis === "inherit" ? {} : { basis: limitBasis }) })));
  constraints.push(...[...guidedRegionalConstraints.values()].map(constraint => ({ ...constraint })));
  const requiredConsumers = guidedRequired.filter(([id, , scope]) => guidedStockScope(scope, stockMode) && $(id).checked).map(([, consumer]) => consumer);
  return { objectives, constraints, requiredConsumers, basis: $("guidedBasis").value,
    allowMixedProtocols: $("guidedStudyMixed").checked };
}
async function guidedStudyInput(scenarioRead) {
  if (!source) throw Error("Load the original pattern first.");
  const number = (id, label) => {
    const raw = $(id).value.trim();
    if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
    return Number(raw);
  };
  if (benchTrioMode() && !benchTrioCandidates) throw Error("Prepare the three alternatives first.");
  const candidates = (benchTrioMode() ? benchTrioCandidates : studyCandidates).map(candidate => ({ ...candidate }));
  const needsTarget = candidates.some(candidate => Object.hasOwn(candidate, "selection"));
  const scope = $("studyTarget").value;
  const target = !needsTarget ? null : scope === "default" ? { scope: "default" } : scope === "all" ?
    { scope: "pieces", ids: source.pieces.map(p => p.id) } : scope === "pieces" ?
      { scope: "pieces", ids: Array.from($("studyPieces").selectedOptions, option => option.value) } : null;
  if (needsTarget && !target) throw Error("Choose the pattern assignment to compare.");
  const allowance = optionalNumberPresent("guidedAllowance", "seam allowance in millimetres") ?
    { seam_allowance_mm: number("guidedAllowance", "seam allowance in millimetres") } : {};
  const stockMode = guidedStockMode();
  if (!["roll", "finite", "job"].includes(stockMode)) throw Error("Choose roll, finite stock or a complete cutting job.");
  const rollSource = $("guidedCuttingSource").value || "form";
  if (stockMode === "roll" && !["form", "file"].includes(rollSource)) throw Error("Choose the roll form or original roll-planning file.");
  const cutting = $("guidedCutting").checked && stockMode === "roll" && rollSource === "form" ? {
    copies: number("guidedCopies", "whole garment copy count"), gap_mm: number("guidedGap", "piece gap in millimetres"),
    edge_margin_mm: number("guidedEdge", "side margin in millimetres"), end_margin_mm: number("guidedEnd", "end margin in millimetres"),
    ...allowance,
  } : undefined;
  // Freeze controls AND files before any read. execute() rejects an obsolete request after edits;
  // original UTF-8 fragments reach Rust without JS number reserialization or BOM replacement.
  const input = { candidates, ...(target ? { target } : {}),
    pieceIds: source.pieces.map(p => p.id), elasticCasingIds: [...elasticTargetIds],
    ...(cutting ? { cutting } : {}), ...guidedComparisonInput(number, stockMode) };
  if (linkedDesignActive()) {
    input.design = guidedDesignInput(number, !!scenarioRead);
    if (guidedDesignAfter.length) input.seamIds = guidedDesignSeamIds();
  }
  const nominatedCaseSource = input.design?.caseKey ? guidedDesignCaseNomination?.source : undefined;
  const retained = [], budget = 16 * 1024 * 1024;
  let sourceBytes = 0;
  const retain = (key, id, label) => {
    const original = id === "fit" ? selectedFitSource() : id === "stockRequest" && selectedStockRequest !== null ? selectedStockRequest :
      roundFiles.has(id) ? roundFiles.get(id) : $(id).files[0];
    if (!original) throw Error(`Choose ${label} first.`);
    const size = typeof original === "string" ? new Blob([original]).size : original.size;
    if (key === "designFit" && size > 256 * 1024) throw Error("Guided alteration fit contract exceeds 256 KiB; no source was read.");
    sourceBytes += size;
    if (sourceBytes > budget) throw Error("Guided study source files exceed 16 MiB combined; no source was read.");
    retained.push({ key, original });
  };
  if (input.design) retain("designFit", "fit", "the section-3 garment fit contract or saved fit targets for linked alterations");
  if ($("guidedCutting").checked) {
    if (stockMode === "roll" && rollSource === "file") retain("cutting", "cutOptions", "the original roll-planning options in section 3");
    if (stockMode === "finite") retain("finiteStock", "stockRequest", "the original finite-stock inventory in section 3");
    if (stockMode === "job") retain("cuttingJob", "cutJobRequest", "the original complete cutting job in section 3");
  }
  if ($("guidedSewing").checked) retain($("sewOptimize").checked ? "sewingSelection" : "sewing", "sewOptions", "the original sewing request in section 3");
  if (stockMode === "roll" && $("guidedPurchasing").checked) {
    retain("quotes", "quotes", "the dated quote book in section 3");
    retain("market", "market", "the comparable market in section 3");
  }
  if (stockMode !== "finite" && $("guidedCombinedCost").checked) input.cutAndSewPurchasing = true;
  if ($("guidedMass").checked) {
    if (has("guidedInventory")) retain("assemblyMass", "guidedInventory", "the sourced assembly inventory");
    else input.assemblyMass = { schema: "ftx-assembly-mass/1", inventory_complete: $("guidedInventoryComplete").checked, extras: [], ...allowance };
  }
  let decodedBytes = 0;
  const [sources, scenario] = await Promise.all([Promise.all(retained.map(async ({ key, original }) => {
    const raw = typeof original === "string" ? original : new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(await original.arrayBuffer());
    const size = new Blob([raw]).size;
    if (key === "designFit" && size > 256 * 1024) throw Error("Guided alteration fit contract exceeds 256 KiB.");
    decodedBytes += size;
    if (decodedBytes > budget) throw Error("Guided study source files exceed 16 MiB combined.");
    JSON.parse(raw);
    return [key, raw];
  })), scenarioRead]);
  const fragments = Object.fromEntries(sources);
  if (input.design?.caseKey && nominatedCaseSource !== scenario?.original) {
    throw Error("The nominated guidance case belongs to a different scenario source. Choose a current case and run the scenario comparison.");
  }
  if (input.design) input.design.fitSpec = fragments.designFit;
  for (const key of ["cutting", "finiteStock", "cuttingJob", "sewing", "sewingSelection", "assemblyMass"]) {
    if (Object.hasOwn(fragments, key)) input[key] = fragments[key];
  }
  if (Object.hasOwn(fragments, "quotes")) input.purchasing = { quotes: fragments.quotes, market: fragments.market };
  const finiteStock = fragments.finiteStock ? JSON.parse(fragments.finiteStock) : null;
  const cuttingJob = fragments.cuttingJob ? JSON.parse(fragments.cuttingJob) : null;
  const retainedPolicies = [fragments.cutting ? JSON.parse(fragments.cutting) : null,
    finiteStock?.options, cuttingJob?.roll, cuttingJob?.finite_stock?.options,
    fragments.assemblyMass ? JSON.parse(fragments.assemblyMass) : null].filter(Boolean);
  if (Object.hasOwn(allowance, "seam_allowance_mm") &&
    retainedPolicies.some(policy => policy.seam_allowance_mm !== allowance.seam_allowance_mm)) {
    throw Error("Retained cutting routes and inventory files must use the same explicit seam allowance override; their source policy is not rewritten.");
  }
  return buildMaterialStudyRequest(input, scenario?.context);
}
function describeScenarioInput(request, original) {
  const value = JSON.parse(request), matrix = value?.schema === "ftx-drape-scenario-matrix/1";
  const cases = matrix && Array.isArray(value.cases) ? value.cases.map(item => item?.scenario) : [value];
  return { request, original, context: { drape: true, surface: cases.some(item => item?.surface != null),
    motion: cases.some(item => item?.motion != null), materialStrain: cases.some(item => item?.material_strain != null),
    contactLoads: cases.some(item => item?.contact_loads != null),
    coverage: cases.some(item => item?.coverage != null), vaporSurface: cases.some(item => item?.vapor_surface != null),
    vaporCoverage: cases.some(item => item?.vapor_coverage != null),
    motionVaporHistory: cases.some(item => item?.motion?.vapor_coverage_history != null),
    motionWetFilm: cases.some(item => item?.motion?.vapor_coverage_history?.wet_film != null),
    transientSurface: cases.some(item => item?.motion?.transient_surface != null),
    textileWater: cases.some(item => hasTextileWaterPolicy(item?.motion?.transient_surface)),
    textileWaterMechanics: cases.some(item => hasTextileWaterMechanicsPolicy(item?.motion?.transient_surface)),
    transientCoverage: cases.some(item => item?.motion?.transient_coverage != null),
    ...(matrix ? { matrix: { maxEvaluations: value.max_evaluations,
      cases: Array.isArray(value.cases) ? value.cases.map(item => ({ key: item?.key,
        surface: item?.scenario?.surface != null, motion: item?.scenario?.motion != null,
        materialStrain: item?.scenario?.material_strain != null,
        contactLoads: item?.scenario?.contact_loads != null,
        coverage: item?.scenario?.coverage != null, vaporSurface: item?.scenario?.vapor_surface != null,
        vaporCoverage: item?.scenario?.vapor_coverage != null,
        motionVaporHistory: item?.scenario?.motion?.vapor_coverage_history != null,
        motionWetFilm: item?.scenario?.motion?.vapor_coverage_history?.wet_film != null,
        transientSurface: item?.scenario?.motion?.transient_surface != null,
        textileWater: hasTextileWaterPolicy(item?.scenario?.motion?.transient_surface),
        textileWaterMechanics: hasTextileWaterMechanicsPolicy(item?.scenario?.motion?.transient_surface),
        transientCoverage: item?.scenario?.motion?.transient_coverage != null,
        ...(item?.comparison != null ? { comparison: item.comparison } : {}) })) : [] } } : {}) }, matrix };
}
function changedGuidedScenarioDraft() {
  ++waterAmbientBindRead;
  if (guidedScenarioMode()) invalidate([guidedMatrixMode() ? "scenarioDraft" : "scenario"], true);
  else controls();
}
function guidedMaterialStrainInput(regions = [...guidedMaterialStrainRegions.values()]) {
  const scope = $("guidedMaterialStrainScope").value || "all", raw = $("guidedMaterialStrainBudget").value.trim();
  if (!["all", "instances", "regions"].includes(scope)) throw Error("Choose all retained cloth, exact instances or named polygon regions for material strain.");
  if (!raw) throw Error("Supply the directional strain triangle-sample allowance.");
  return buildMaterialStrainRequest({ schema: scope === "regions" ? "ftx-material-strain/2" : "ftx-material-strain/1",
    ...(scope === "regions" ? { regions } : scope === "instances" ?
      { instances: $("guidedMaterialStrainInstances").value.split(/\r?\n/).filter(line => line.length) } : {}),
    max_triangle_samples: Number(raw) });
}
function showGuidedMaterialStrainRegions() {
  const parent = $("guidedMaterialStrainRegions"); parent.replaceChildren(); guidedMaterialStrainRegionButtons.length = 0;
  for (const [id, region] of guidedMaterialStrainRegions) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${id} on ${region.instance}: ${region.selector.polygon_mm.map(point => point.join(", ")).join("; ")} mm`;
    const current = () => source && guidedScenarioMode() && $("guidedMaterialStrain").checked &&
      $("guidedMaterialStrainScope").value === "regions" && guidedMaterialStrainRegions.get(id) === region;
    const edit = document.createElement("button"); edit.type = "button"; edit.textContent = `Edit strain region ${id}`;
    edit.onclick = () => {
      if (!current()) return;
      $("guidedMaterialStrainRegionName").value = id; $("guidedMaterialStrainRegionInstance").value = region.instance;
      $("guidedMaterialStrainRegionPolygon").value = region.selector.polygon_mm.map(point => point.join(", ")).join("\n");
      changedGuidedScenarioDraft();
    };
    const remove = document.createElement("button"); remove.type = "button"; remove.textContent = `Remove strain region ${id}`;
    remove.onclick = () => {
      if (!current()) return;
      guidedMaterialStrainRegions.delete(id); showGuidedMaterialStrainRegions(); changedGuidedScenarioDraft();
    };
    row.append(label, edit, remove); parent.append(row); guidedMaterialStrainRegionButtons.push(edit, remove);
  }
  $("guidedMaterialStrainRegionsSummary").textContent = guidedMaterialStrainRegions.size ?
    `${guidedMaterialStrainRegions.size} of 256 named regions saved. Only saved regions run; each must select at least one retained triangle, with no shared triangles.` :
    "No regions saved. Name a region, enter its physical instance and polygon, then save it before running this scope.";
}
function saveGuidedMaterialStrainRegion() {
  if (!source || !guidedScenarioMode() || !$("guidedMaterialStrain").checked || $("guidedMaterialStrainScope").value !== "regions") return;
  try {
    const raw = $("guidedMaterialStrainRegionPolygon").value;
    if (raw.length > 8192) throw Error("The region polygon must fit within 8192 characters.");
    const polygon = raw.split(/\r?\n/).filter(line => line.trim()).map(line => {
      const point = line.split(",").map(coordinate => coordinate.trim());
      if (point.length !== 2 || point.some(coordinate => !coordinate || !Number.isFinite(Number(coordinate)))) {
        throw Error("Enter one finite x, y pair per line for the flat-material polygon in millimetres.");
      }
      return point.map(Number);
    });
    const region = { id: $("guidedMaterialStrainRegionName").value, instance: $("guidedMaterialStrainRegionInstance").value,
      selector: { kind: "whole_triangle_centroid", polygon_mm: polygon } };
    const next = new Map(guidedMaterialStrainRegions); next.set(region.id, region);
    guidedMaterialStrainInput([...next.values()]);
    guidedMaterialStrainRegions.set(region.id, region);
    showGuidedMaterialStrainRegions(); changedGuidedScenarioDraft();
  } catch (e) { error(String(e.message || e)); }
}
function guidedContactLoadsInput(regions = [...guidedContactRegions.values()]) {
  const scope = $("guidedContactLoadsScope").value || "all";
  if (!["all", "instances", "regions"].includes(scope)) throw Error("Choose all retained cloth, exact instances or named polygon regions for body contact loads.");
  const vertexBudget = $("guidedContactVertexBudget").value.trim(), pairBudget = $("guidedContactPairBudget").value.trim();
  if (!vertexBudget || !pairBudget) throw Error("Supply both body contact vertex-sample and candidate-pair allowances.");
  return buildContactLoadsRequest({ schema: scope === "regions" ? "ftx-contact-loads/2" : "ftx-contact-loads/1",
    ...(scope === "regions" ? { regions } : scope === "instances" ?
      { instances: $("guidedContactLoadsInstances").value.split(/\r?\n/).filter(line => line.length) } : {}),
    max_vertex_samples: Number(vertexBudget), max_pair_evaluations: Number(pairBudget) });
}
function showGuidedContactRegions() {
  const parent = $("guidedContactRegions"); parent.replaceChildren(); guidedContactRegionButtons.length = 0;
  for (const [id, region] of guidedContactRegions) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = id + " on " + region.instance + ": " + region.selector.polygon_mm.map(point => point.join(", ")).join("; ") + " mm";
    const current = () => source && guidedScenarioMode() && $("guidedContactLoads").checked &&
      $("guidedContactLoadsScope").value === "regions" && guidedContactRegions.get(id) === region;
    const edit = document.createElement("button"); edit.type = "button"; edit.textContent = "Edit contact region " + id;
    edit.onclick = () => {
      if (!current()) return;
      $("guidedContactRegionName").value = id; $("guidedContactRegionInstance").value = region.instance;
      $("guidedContactRegionPolygon").value = region.selector.polygon_mm.map(point => point.join(", ")).join("\n");
      changedGuidedScenarioDraft();
    };
    const remove = document.createElement("button"); remove.type = "button"; remove.textContent = "Remove contact region " + id;
    remove.onclick = () => {
      if (!current()) return;
      guidedContactRegions.delete(id); showGuidedContactRegions(); changedGuidedScenarioDraft();
    };
    row.append(label, edit, remove); parent.append(row); guidedContactRegionButtons.push(edit, remove);
  }
  $("guidedContactRegionsSummary").textContent = guidedContactRegions.size ?
    guidedContactRegions.size + " of 256 named regions saved. Only saved regions run; each needs retained triangles, with no shared triangles." :
    "No regions saved. Name a region, enter its physical instance and polygon, then save it before running this scope.";
}
function saveGuidedContactRegion() {
  if (!source || !guidedScenarioMode() || !$("guidedContactLoads").checked || $("guidedContactLoadsScope").value !== "regions") return;
  try {
    const raw = $("guidedContactRegionPolygon").value;
    if (raw.length > 8192) throw Error("The region polygon must fit within 8192 characters.");
    const polygon = raw.split(/\r?\n/).filter(line => line.trim()).map(line => {
      const point = line.split(",").map(coordinate => coordinate.trim());
      if (point.length !== 2 || point.some(coordinate => !coordinate || !Number.isFinite(Number(coordinate)))) {
        throw Error("Enter one finite x, y pair per line for the flat-material polygon in millimetres.");
      }
      return point.map(Number);
    });
    const region = { id: $("guidedContactRegionName").value, instance: $("guidedContactRegionInstance").value,
      selector: { kind: "whole_triangle_centroid", polygon_mm: polygon } };
    const next = new Map(guidedContactRegions); next.set(region.id, region);
    guidedContactLoadsInput([...next.values()]);
    guidedContactRegions.set(region.id, region);
    showGuidedContactRegions(); changedGuidedScenarioDraft();
  } catch (e) { error(String(e.message || e)); }
}
function showGuidedCoverageTopology() {
  guidedCoverageButtons.length = 0;
  for (const [entries, id, describe, removeLabel] of [
    [guidedCoverageLayers, "guidedCoverageLayers", entry => `${entry.instance} → ${entry.layer}`, entry => `Remove layer for ${entry.instance}`],
    [guidedCoverageInterfaces, "guidedCoverageInterfaces", entry => `${entry.inner} → ${entry.outer}: ${entry.resistance_m2_k_w} m² K/W; ${entry.basis}`,
      entry => `Remove interface ${entry.inner} → ${entry.outer}`],
  ]) {
    const parent = $(id); parent.replaceChildren();
    for (const [key, entry] of entries) {
      const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
      row.className = "study-choice"; label.textContent = describe(entry);
      remove.type = "button"; remove.textContent = removeLabel(entry);
      remove.onclick = () => {
        if (!source || !guidedScenarioMode() || !guidedCoverageTopologyActive() || entries.get(key) !== entry) return;
        entries.delete(key); showGuidedCoverageTopology(); changedGuidedScenarioDraft();
      };
      row.append(label, remove); parent.append(row); guidedCoverageButtons.push(remove);
    }
  }
  $("guidedCoverageTopologySummary").textContent = `${guidedCoverageLayers.size} saved instance assignment(s), ${guidedCoverageInterfaces.size} directed interface(s).`;
}
function saveGuidedCoverageTopology(interfaceRow) {
  if (!source || !guidedScenarioMode() || !guidedCoverageTopologyActive()) return;
  try {
    const name = (id, label) => {
      const value = $(id).value;
      if (!value.trim() || new Blob([value]).size > 4096) throw Error(`${label} needs a nonempty exact name or basis of at most 4096 UTF-8 bytes.`);
      return value;
    };
    if (interfaceRow) {
      const inner = name("guidedCoverageInner", "Inner layer"), outer = name("guidedCoverageOuter", "Outer layer");
      const names = new Set([...guidedCoverageLayers.values()].map(entry => entry.layer));
      if (inner === outer || !names.has(inner) || !names.has(outer)) throw Error("Choose two different saved physical layer names for this directed interface.");
      const raw = $("guidedCoverageResistance").value.trim(), resistance = Number(raw);
      if (!raw || !Number.isFinite(resistance) || resistance < 0) throw Error("Declare a finite nonnegative interface resistance, including an explicit zero when intended.");
      const basis = name("guidedCoverageBasis", "Interface source or explicit assumption"), key = JSON.stringify([inner, outer]);
      if (!guidedCoverageInterfaces.has(key) && guidedCoverageInterfaces.size >= 4096) throw Error("Coverage permits at most 4096 directed interfaces.");
      guidedCoverageInterfaces.set(key, { inner, outer, resistance_m2_k_w: resistance, basis });
    } else {
      const instance = name("guidedCoverageInstance", "Physical instance"), layer = name("guidedCoverageLayer", "Physical layer");
      if (!guidedCoverageLayers.has(instance) && guidedCoverageLayers.size >= 65536) throw Error("Coverage permits at most 65536 physical-instance assignments.");
      guidedCoverageLayers.set(instance, { instance, layer });
    }
    showGuidedCoverageTopology(); changedGuidedScenarioDraft();
  } catch (e) { error(String(e.message || e)); }
}
function guidedCoverageTopologyInput(number) {
  return { bodyTriangleIds: $("guidedCoverageTriangles").value,
    instanceLayers: [...guidedCoverageLayers.values()].map(entry => ({ ...entry })),
    settings: { max_distance_m: number("guidedCoverageDistance", "coverage search distance in metres"),
      min_normal_cosine: number("guidedCoverageCosine", "coverage minimum normal cosine"),
      separation_tolerance_m: number("guidedCoverageSeparation", "coverage separation tolerance in metres"),
      cells_per_layer: number("guidedCoverageCells", "coverage through-thickness cells per layer"),
      interfaces: [...guidedCoverageInterfaces.values()].map(entry => ({ ...entry })) } };
}
function guidedCoverageInput(number) {
  const exterior = exteriorInput("guidedCoverageExterior", number);
  return buildMaterialCoverageRequest({ ...guidedCoverageTopologyInput(number),
    boundary: filmInput("guidedCoverage", number, exterior),
    ...(exterior ? { exterior, bareBoundary: filmInput("guidedCoverageBare", number) } : {}),
  });
}
function guidedMatrixAllowance() {
  const raw = $("guidedScenarioMatrixBudget").value.trim(), value = Number(raw);
  if (!raw || !Number.isSafeInteger(value) || value < 1 || value > 64) throw Error("Declare a named-case evaluation allowance from 1 to 64.");
  return value;
}
async function scenarioInput() {
  if (guidedMatrixMode()) {
    const original = guidedScenarioDraftSource;
    const request = buildMaterialScenarioMatrixRequest({ maxEvaluations: guidedMatrixAllowance(), cases: guidedScenarioDrafts });
    return describeScenarioInput(request, original);
  }
  if (!guidedScenarioMode()) {
    const original = scenarioSourceFile();
    return describeScenarioInput(await read("scenarioRequest"), original);
  }
  return guidedScenarioInput();
}
function guidedMotionHeatingInput(domain) {
  return Object.fromEntries(guidedMotionHeating.filter(([suffix]) => $("guidedMotion" + domain + suffix).checked)
    .map(([, field]) => [field, "uniform_reference_thickness"]));
}
function guidedMotionInput(keyframes = guidedMotionKeyframes, includeHeat = true, includeWind = true) {
  const number = (id, label) => {
    const raw = $(id).value.trim();
    if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
    return Number(raw);
  };
  const motion = {
    keyframes: keyframes.map(({ heat_boundary, heat_exterior, coverage_boundary, coverage_exterior,
      coverage_bare_boundary, coverage_exposed_boundary, coverage_exposed_exterior, air_velocity_m_s, ...frame }) =>
      ({ ...frame, ...(frame.arm_pose ? { arm_pose: { ...frame.arm_pose } } : {}),
        ...(frame.elbow_pose ? { elbow_pose: { ...frame.elbow_pose } } : {}),
        ...(frame.leg_pose ? { leg_pose: { ...frame.leg_pose } } : {}),
        ...(frame.leg_joint_pose ? { leg_joint_pose: { ...frame.leg_joint_pose } } : {}),
        ...(frame.root_translation_m ? { root_translation_m: frame.root_translation_m.slice() } : {}),
        ...(frame.root_rotation_rad ? { root_rotation_rad: frame.root_rotation_rad.slice() } : {}) })),
    max_step_s: number("guidedMotionStep", "maximum motion substep in seconds"),
    max_trials: number("guidedMotionTrials", "trajectory substep allowance"),
    max_pairs: number("guidedMotionPairs", "collision candidate allowance"),
    max_sample_vertices: number("guidedMotionVertices", "retained motion vertex allowance"),
  };
  const turn = $("guidedMotionTurn");
  // A number input can report empty text for an incomplete exponent.
  if (turn.validity?.badInput || turn.value.trim()) {
    motion.max_cloth_turn_deg = number("guidedMotionTurn", "cloth turn limit in degrees");
  }
  if ($("guidedMotionCarry").checked) {
    motion.carry_radius_m = number("guidedMotionCarryRadiusMm", "carry radius in millimetres") * 1e-3;
  }
  if (includeWind && $("guidedMotionWind").checked) {
    motion.air_velocity_schedule_m_s = keyframes.map((frame, index) => {
      if (!Array.isArray(frame.air_velocity_m_s) || frame.air_velocity_m_s.length !== 3) {
        throw Error(`Save explicit X, Y and Z wind velocities for motion endpoint ${index + 1}; replace that endpoint to complete its interval.`);
      }
      return frame.air_velocity_m_s.slice();
    });
  }
  if ($("guidedMotionPoseSampling").checked) {
    motion.source_pose_sampling = {
      max_step_s: number("guidedMotionPoseStep", "maximum interval between source body poses"),
      max_segments: number("guidedMotionPoseSegments", "source pose segment allowance"),
    };
  }
  if (includeHeat && $("guidedMotionHeat").checked) {
    const profiles = $("guidedMotionHeatInitialMode").value === "profiles";
    if (profiles && !guidedMotionHeatProfiles.size) throw Error("Save an initial temperature profile for every retained physical instance.");
    motion.transient_surface = { schema: "ftx-motion-surface-heat/1", ...guidedMotionHeatingInput("Heat"),
      // Profile mode owns every initial cell; the required compatibility scalar is unused natively.
      initial_temperature_c: profiles ? guidedMotionHeatProfiles.values().next().value.temperatures_c[0] :
        number("guidedMotionHeatInitial", "initial textile temperature"),
      ...(profiles ? { initial_instance_temperature_profiles_c:
        Object.fromEntries([...guidedMotionHeatProfiles].map(([instance, entry]) => [instance, entry.temperatures_c.slice()])) } :
        guidedMotionHeatInitials.size ? { initial_instance_temperatures_c:
        Object.fromEntries([...guidedMotionHeatInitials].map(([instance, entry]) => [instance, entry.temperature_c])) } : {}),
      cells_per_layer: number("guidedMotionHeatCells", "through-sheet cell count"),
      boundaries: keyframes.map((frame, index) => {
        if (!frame.heat_boundary) throw Error(`Keyframe ${index + 1} has no saved heat conditions. Enter its four conditions and replace that endpoint.`);
        return { ...frame.heat_boundary };
      }),
      max_step_s: number("guidedMotionHeatStep", "maximum thermal substep in seconds"),
      max_cell_steps: number("guidedMotionHeatBudget", "temperature-cell advance allowance"),
    };
    if (keyframes.some(frame => frame.heat_exterior)) {
      motion.transient_surface.exterior_exchange = keyframes.map((frame, index) => {
        if (!frame.heat_exterior) {
          throw Error(`Keyframe ${index + 1} has film-only sheet heat. Replace it with qualified exterior conditions, or replace all sheet intervals to use films.`);
        }
        return buildMaterialExteriorExchange(frame.heat_exterior);
      });
    }
  }
  if (includeHeat && $("guidedMotionCoverage").checked) {
    motion.transient_coverage = { schema: "ftx-motion-coverage-heat/1", ...guidedMotionHeatingInput("Coverage"),
      ...JSON.parse(buildMaterialCoverageTopology(guidedCoverageTopologyInput(number))),
      initial_temperature_c: number("guidedMotionCoverageInitial", "initial coverage textile temperature"),
      ...(guidedMotionCoverageInitials.size ? { initial_instance_temperatures_c:
        Object.fromEntries([...guidedMotionCoverageInitials].map(([instance, entry]) => [instance, entry.temperature_c])) } : {}),
      boundaries: keyframes.map((frame, index) => {
        if (!frame.coverage_boundary) throw Error(`Keyframe ${index + 1} has no saved body/layer heat conditions. Replace that endpoint with explicit conditions.`);
        return { ...frame.coverage_boundary };
      }),
      exposed_boundaries: keyframes.map((frame, index) => {
        if (!Object.hasOwn(frame, "coverage_exposed_boundary")) throw Error(`Keyframe ${index + 1} has no saved exposed-cloth choice. Choose adiabatic or separate films and replace that endpoint.`);
        return frame.coverage_exposed_boundary === null ? null : { ...frame.coverage_exposed_boundary };
      }),
      max_step_s: number("guidedMotionCoverageStep", "maximum coverage thermal substep in seconds"),
      max_cell_steps: number("guidedMotionCoverageBudget", "coverage temperature-cell advance allowance"),
      max_geometry_operations: number("guidedMotionCoverageGeometryBudget", "coverage geometry-operation allowance"),
    };
    if (keyframes.some(frame => frame.coverage_exterior || frame.coverage_bare_boundary)) {
      motion.transient_coverage.exterior_exchange = keyframes.map(frame =>
        frame.coverage_exterior ? buildMaterialExteriorExchange(frame.coverage_exterior) : null);
      motion.transient_coverage.bare_boundaries = keyframes.map(frame =>
        frame.coverage_bare_boundary ? { ...frame.coverage_bare_boundary } : null);
    }
    if (keyframes.some(frame => frame.coverage_exposed_exterior)) {
      motion.transient_coverage.exposed_exterior_exchange = keyframes.map(frame =>
        frame.coverage_exposed_exterior ? buildMaterialExteriorExchange(frame.coverage_exposed_exterior) : null);
    }
  }
  return { motion, maxMotionTrials: number("guidedScenarioMotionTrials", "case motion-attempt allowance") };
}
function showGuidedMotionHeatInitials(domain = "Heat") {
  const initials = domain === "Coverage" ? guidedMotionCoverageInitials : guidedMotionHeatInitials;
  const buttons = domain === "Coverage" ? guidedMotionCoverageInitialButtons : guidedMotionHeatInitialButtons;
  const prefix = `guidedMotion${domain}`, parent = $(prefix + "Instances"); parent.replaceChildren(); buttons.length = 0;
  for (const [instance, entry] of initials) {
    const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
    row.className = "study-choice"; label.textContent = `${instance}: ${entry.temperature_c} °C initially`;
    remove.type = "button"; remove.textContent = `Remove initial temperature for ${instance}`;
    remove.onclick = () => {
      if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$(prefix).checked || initials.get(instance) !== entry
        || domain === "Heat" && $("guidedMotionHeatInitialMode").value === "profiles") return;
      initials.delete(instance); showGuidedMotionHeatInitials(domain); changedGuidedMotionDraft();
    };
    row.append(label, remove); parent.append(row); buttons.push(remove);
  }
  $(prefix + "InstancesSummary").textContent = initials.size ?
    `${initials.size} saved initial-temperature override(s). Unlisted retained instances use the explicit default above.` :
    "No instance overrides saved. Every retained instance uses the explicit default above.";
}
function saveGuidedMotionHeatInitial(domain = "Heat") {
  const prefix = `guidedMotion${domain}`, initials = domain === "Coverage" ? guidedMotionCoverageInitials : guidedMotionHeatInitials;
  if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$(prefix).checked
    || domain === "Heat" && $("guidedMotionHeatInitialMode").value === "profiles") return;
  try {
    const instance = $(prefix + "Instance").value, raw = $(prefix + "InstanceInitial").value.trim();
    const temperature = Number(raw);
    if (!instance.trim()) throw Error("Supply the exact physical instance name for this initial temperature.");
    if (!raw || !Number.isFinite(temperature) || temperature < -273.15) {
      throw Error("The instance's initial temperature must be finite and at least -273.15 °C.");
    }
    if (!initials.has(instance) && initials.size >= 65536) {
      throw Error("Save at most 65536 initial instance temperatures.");
    }
    // Replace the immutable entry, so an obsolete row cannot remove a later saved temperature.
    initials.set(instance, { temperature_c: temperature });
    showGuidedMotionHeatInitials(domain); changedGuidedMotionDraft();
  } catch (e) { error(String(e.message || e)); }
}
function showGuidedMotionHeatProfiles() {
  const parent = $("guidedMotionHeatProfiles"); parent.replaceChildren(); guidedMotionHeatProfileButtons.length = 0;
  for (const [instance, entry] of guidedMotionHeatProfiles) {
    const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
    row.className = "study-choice"; label.textContent = `${instance}: ${entry.temperatures_c.join(", ")} °C, inside to outside`;
    remove.type = "button"; remove.textContent = `Remove initial profile for ${instance}`;
    remove.onclick = () => {
      if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$("guidedMotionHeat").checked
        || $("guidedMotionHeatInitialMode").value !== "profiles" || guidedMotionHeatProfiles.get(instance) !== entry) return;
      guidedMotionHeatProfiles.delete(instance); showGuidedMotionHeatProfiles(); changedGuidedMotionDraft();
    };
    row.append(label, remove); parent.append(row); guidedMotionHeatProfileButtons.push(remove);
  }
  $("guidedMotionHeatProfilesSummary").textContent = guidedMotionHeatProfiles.size ?
    `${guidedMotionHeatProfiles.size} saved profiles. Every retained instance must be covered, with one value per cell.` :
    "No profiles saved. Every retained instance needs an explicit profile.";
}
function saveGuidedMotionHeatProfile() {
  if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$("guidedMotionHeat").checked
    || $("guidedMotionHeatInitialMode").value !== "profiles") return;
  try {
    const instance = $("guidedMotionHeatProfileInstance").value, raw = $("guidedMotionHeatProfileValues").value.trim();
    const count = Number($("guidedMotionHeatCells").value);
    if (!instance.trim()) throw Error("Supply the exact physical instance name for this initial profile.");
    if (!Number.isSafeInteger(count) || count < 1 || count > 64) throw Error("Choose 1–64 cells through each sheet first.");
    const fields = raw.split(",").map(value => value.trim()), values = fields.map(Number);
    if (fields.length !== count || fields.some(value => !value)
      || values.some(value => !Number.isFinite(value) || value < -273.15)) {
      throw Error(`Supply exactly ${count} finite cell temperatures of at least -273.15 °C, from inside to outside.`);
    }
    if (!guidedMotionHeatProfiles.has(instance) && guidedMotionHeatProfiles.size >= 65536) throw Error("Save at most 65536 initial profiles.");
    guidedMotionHeatProfiles.set(instance, { temperatures_c: values });
    showGuidedMotionHeatProfiles(); changedGuidedMotionDraft();
  } catch (e) { error(String(e.message || e)); }
}
function motionExteriorSummary(exterior) {
  const radiation = exterior.radiation;
  return `qualified exterior: air ${exterior.air_c} °C; convection ${exterior.convection_w_m2_k} W/m² K ` +
    `(${exterior.convection_evidence}; source ${exterior.convection_source.reference}, ${exterior.convection_source.accessed_on}); ` +
    (radiation ? `radiation at ${radiation.ambient_c} °C from ` + (radiation.automatic_material_face ?
      "each material's qualified optical face mapping" : `material property ${radiation.emissivity_property} on face ${radiation.exposed_face}`) :
      "radiation omitted");
}
function showGuidedMotionKeyframes() {
  const parent = $("guidedMotionKeyframes"); parent.replaceChildren(); guidedMotionButtons.length = 0;
  for (const [index, frame] of guidedMotionKeyframes.entries()) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${index + 1}: ${frame.time_s} s; ` +
      (frame.arm_pose ? `left arm ${frame.arm_pose.left_abduction_deg}°, right arm ${frame.arm_pose.right_abduction_deg}°; ` :
        `arms ${frame.arm_abduction_deg}°; `) +
      (frame.elbow_pose ? `left elbow ${frame.elbow_pose.left_flexion_deg}°, right elbow ${frame.elbow_pose.right_flexion_deg}° from straight; ` : "elbows straight; ") +
      (frame.leg_joint_pose ?
        `independent legs (L hip ${frame.leg_joint_pose.left_hip_deg}°, knee ${frame.leg_joint_pose.left_knee_deg}°, ankle ${frame.leg_joint_pose.left_ankle_deg}°` +
        `${frame.leg_joint_pose.left_hip_abduction_deg ? `, abd ${frame.leg_joint_pose.left_hip_abduction_deg}°` : ""}; ` +
        `R hip ${frame.leg_joint_pose.right_hip_deg}°, knee ${frame.leg_joint_pose.right_knee_deg}°, ankle ${frame.leg_joint_pose.right_ankle_deg}°` +
        `${frame.leg_joint_pose.right_hip_abduction_deg ? `, abd ${frame.leg_joint_pose.right_hip_abduction_deg}°` : ""}).` :
        frame.leg_pose ? `${frame.leg_pose.posture} at fraction ${frame.leg_pose.fraction}.` : "standing legs.");
    if (frame.root_translation_m) label.textContent += ` World offset (m): ${frame.root_translation_m.join(", ")}.`;
    if (frame.root_rotation_rad) label.textContent += ` Root rotation vector (rad): ${frame.root_rotation_rad.join(", ")}.`;
    if (frame.air_velocity_m_s) {
      const start = index ? guidedMotionKeyframes[index - 1].time_s : 0;
      label.textContent += ` Saved wind for ${start}–${frame.time_s} s: [${frame.air_velocity_m_s.join(", ")}] m/s${$("guidedMotionWind").checked ? "." : " (inactive)."}`;
    } else if ($("guidedMotionWind").checked) label.textContent += " Wind not saved; replace this endpoint to supply X, Y and Z.";
    if (frame.heat_boundary) {
      const film = frame.heat_boundary, start = index ? guidedMotionKeyframes[index - 1].time_s : 0;
      label.textContent += ` Saved heat for ${start}–${frame.time_s} s: inside ${film.inside_c} °C / ${film.inside_resistance_m2_k_w} m² K/W; ` +
        (frame.heat_exterior ? `${motionExteriorSummary(frame.heat_exterior)}.` :
          `outside ${film.outside_c} °C / ${film.outside_resistance_m2_k_w} m² K/W.`);
    } else if ($("guidedMotionHeat").checked) label.textContent += " Heat conditions not saved; replace this endpoint to add them.";
    if (frame.coverage_boundary) {
      const film = frame.coverage_boundary, exposed = frame.coverage_exposed_boundary;
      label.textContent += ` Saved body/layer heat: inside ${film.inside_c} °C / ${film.inside_resistance_m2_k_w} m² K/W; ` +
        (frame.coverage_exterior ? `${motionExteriorSummary(frame.coverage_exterior)}. ` :
          `outside ${film.outside_c} °C / ${film.outside_resistance_m2_k_w} m² K/W. `) +
        (exposed === null ? "Exposed cloth: adiabatic." : exposed ?
          `Exposed cloth: inside ${exposed.inside_c} °C / ${exposed.inside_resistance_m2_k_w} m² K/W; ` +
            (frame.coverage_exposed_exterior ? `${motionExteriorSummary(frame.coverage_exposed_exterior)}.` :
              `outside ${exposed.outside_c} °C / ${exposed.outside_resistance_m2_k_w} m² K/W.`) :
          "Exposed-cloth conditions not saved.");
      if (frame.coverage_bare_boundary) {
        const bare = frame.coverage_bare_boundary;
        label.textContent += ` Bare-body films: inside ${bare.inside_c} °C / ${bare.inside_resistance_m2_k_w} m² K/W; ` +
          `outside ${bare.outside_c} °C / ${bare.outside_resistance_m2_k_w} m² K/W.`;
      }
    } else if ($("guidedMotionCoverage").checked) label.textContent += " Body/layer heat conditions not saved; replace this endpoint to add them.";
    row.append(label);
    const replace = document.createElement("button"); replace.type = "button";
    replace.textContent = `Replace keyframe ${index + 1} from current controls`;
    replace.onclick = () => saveGuidedMotionKeyframe(frame);
    const remove = document.createElement("button"); remove.type = "button";
    remove.textContent = `Remove keyframe ${index + 1}`;
    remove.onclick = () => {
      const current = guidedMotionKeyframes.indexOf(frame);
      if (current < 0 || guidedMotionMode() !== "form") return;
      guidedMotionKeyframes.splice(current, 1); changedGuidedMotionDraft();
    };
    row.append(replace, remove); guidedMotionButtons.push(replace, remove); parent.append(row);
  }
  $("guidedMotionSummary").textContent = guidedMotionKeyframes.length ?
    `${guidedMotionKeyframes.length} of 16 keyframes saved, through ${guidedMotionKeyframes.at(-1).time_s} s. Only added endpoints run.` :
    "No motion keyframes saved. Declare an endpoint time and pose, then add it before running motion.";
}
function motionIntervalBounds(index) {
  const frame = guidedMotionKeyframes[index];
  if (!frame) return null;
  return { start_s: index ? guidedMotionKeyframes[index - 1].time_s : 0, end_s: frame.time_s };
}
function syncGuidedMotionWaterAmbientIntervals() {
  for (const [index, entry] of [...guidedMotionWaterAmbientIntervals.entries()]) {
    const bounds = motionIntervalBounds(index);
    if (!bounds || entry.start_s !== bounds.start_s || entry.end_s !== bounds.end_s) {
      guidedMotionWaterAmbientIntervals.delete(index);
    }
  }
  const select = $("guidedMotionWaterAmbientInterval"), previous = select.value;
  select.replaceChildren(...guidedMotionKeyframes.map((frame, index) => {
    const start = index ? guidedMotionKeyframes[index - 1].time_s : 0;
    const option = document.createElement("option");
    option.value = String(index);
    option.textContent = `Interval ${index + 1}: ${start}–${frame.time_s} s`;
    return option;
  }));
  select.value = previous !== "" && guidedMotionKeyframes[Number(previous)] ? previous : (guidedMotionKeyframes.length ? "0" : "");
  const parent = $("guidedMotionWaterAmbientIntervals");
  parent.replaceChildren(); guidedMotionWaterAmbientButtons.length = 0;
  for (let index = 0; index < guidedMotionKeyframes.length; index++) {
    const entry = guidedMotionWaterAmbientIntervals.get(index);
    if (!entry) continue;
    const row = document.createElement("div"), label = document.createElement("span");
    row.className = "study-choice";
    label.textContent = `Interval ${index + 1} (${entry.start_s}–${entry.end_s} s): ${entry.label}`;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = `Remove ambient source for interval ${index + 1}`;
    remove.onclick = () => {
      if (guidedMotionWaterAmbientIntervals.get(index) !== entry) return;
      ++waterAmbientBindRead;
      guidedMotionWaterAmbientIntervals.delete(index);
      syncGuidedMotionWaterAmbientIntervals();
      if (guidedMotionMode() === "form" && $("guidedMotionHeat").checked &&
          ($("guidedMotionWaterMode").value || "none") === "direct" &&
          ($("guidedMotionWaterAmbientMode").value || "none") === "intervals") changedGuidedScenarioDraft();
      else controls();
    };
    row.append(label, remove); guidedMotionWaterAmbientButtons.push(remove); parent.append(row);
  }
  const total = guidedMotionKeyframes.length, boundCount = guidedMotionWaterAmbientIntervals.size;
  $("guidedMotionWaterAmbientIntervalsSummary").textContent = !total ?
    "Save motion keyframes first, then bind one original ambient vapor exchange source per interval." :
    boundCount === total ?
      `All ${total} saved motion intervals have bound original ambient vapor exchange sources.` :
      `${boundCount} of ${total} saved motion intervals bound. Bind every interval before running per-interval ambient exchange.`;
}
async function saveGuidedMotionWaterAmbientInterval() {
  if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$("guidedMotionHeat").checked ||
      ($("guidedMotionWaterMode").value || "none") !== "direct" ||
      ($("guidedMotionWaterAmbientMode").value || "none") !== "intervals") return;
  const revision = ++waterAmbientBindRead;
  try {
    const rawIndex = $("guidedMotionWaterAmbientInterval").value;
    const index = rawIndex === "" ? NaN : Number(rawIndex);
    const bounds = motionIntervalBounds(index);
    if (!Number.isSafeInteger(index) || !bounds) throw Error("Choose a saved motion interval first.");
    const file = $("guidedMotionWaterAmbientIntervalFile").files?.[0];
    if (!file) throw Error("Choose an original ambient vapor exchange JSON file for this motion interval.");
    if (file.size > 16 * 1024 * 1024) throw Error("Interval ambient vapor exchange source exceeds 16 MiB.");
    const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(await file.arrayBuffer());
    if (revision !== waterAmbientBindRead || !source || !guidedScenarioMode() || guidedMotionMode() !== "form" ||
        !$("guidedMotionHeat").checked || ($("guidedMotionWaterMode").value || "none") !== "direct" ||
        ($("guidedMotionWaterAmbientMode").value || "none") !== "intervals") return;
    if (new Blob([raw]).size > 16 * 1024 * 1024) throw Error("Interval ambient vapor exchange source exceeds 16 MiB.");
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed) || parsed.schema !== "ftx-textile-vapor-exchange/1") {
      throw Error("Original interval ambient vapor exchange boundary must be an ftx-textile-vapor-exchange/1 JSON object.");
    }
    const latestBounds = motionIntervalBounds(index);
    if (!latestBounds || latestBounds.start_s !== bounds.start_s || latestBounds.end_s !== bounds.end_s) {
      throw Error("Saved motion intervals changed while reading the ambient source; bind it again.");
    }
    const ref = typeof parsed.source?.reference === "string" && parsed.source.reference.trim() ?
      parsed.source.reference.trim() : (file.name || "original source");
    guidedMotionWaterAmbientIntervals.set(index, { ...bounds, label: ref, raw });
    syncGuidedMotionWaterAmbientIntervals();
    changedGuidedScenarioDraft();
  } catch (e) {
    if (revision !== waterAmbientBindRead) return;
    error(String(e.message || e));
  }
}
function changedGuidedMotionDraft() {
  ++waterAmbientBindRead;
  showGuidedMotionKeyframes();
  syncGuidedMotionWaterAmbientIntervals();
  changedGuidedScenarioDraft();
}
function saveGuidedMotionKeyframe(replacing = null) {
  if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form") return;
  try {
    const number = (id, label) => {
      const raw = $(id).value.trim();
      if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
      return Number(raw);
    };
    const legs = $("guidedMotionLegs").value;
    if (!["standing", "seated", "squat", "joints"].includes(legs)) {
      throw Error("Choose standing, seated, squat or independent leg joints explicitly.");
    }
    const frame = { time_s: number("guidedMotionTime", "endpoint time in seconds"),
      arm_abduction_deg: number("guidedMotionArm", "arm angle in degrees"),
      ...(legs === "seated" || legs === "squat" ? { leg_pose: { posture: legs, fraction: number("guidedMotionLegFraction", "leg-pose fraction") } } : {}) };
    if (legs === "joints") {
      frame.leg_joint_pose = Object.fromEntries(
        legJointFields.map(([suffix, field, label]) => [field, number("guidedMotionLeg" + suffix, label)]),
      );
    }
    if ($("guidedMotionIndependentArms").checked) frame.arm_pose = {
      left_abduction_deg: number("guidedMotionArmLeft", "left arm angle in degrees"),
      right_abduction_deg: number("guidedMotionArmRight", "right arm angle in degrees"),
    };
    if ($("guidedMotionElbows").checked) frame.elbow_pose = {
      left_flexion_deg: number("guidedMotionElbowLeft", "left elbow flexion in degrees"),
      right_flexion_deg: number("guidedMotionElbowRight", "right elbow flexion in degrees"),
    };
    if ($("guidedMotionTranslate").checked) frame.root_translation_m = ["X", "Y", "Z"]
      .map(axis => number("guidedMotionRoot" + axis, `world ${axis} displacement in metres`));
    if ($("guidedMotionRotate").checked) frame.root_rotation_rad = ["X", "Y", "Z"]
      .map(axis => number("guidedMotionRotation" + axis, `root rotation-vector ${axis} component in radians`));
    if ($("guidedMotionWind").checked) {
      frame.air_velocity_m_s = ["X", "Y", "Z"]
        .map(axis => number("guidedMotionWind" + axis, `world ${axis} air velocity in metres per second`));
    } else if (replacing?.air_velocity_m_s) {
      frame.air_velocity_m_s = replacing.air_velocity_m_s.slice();
    }
    if ($("guidedMotionHeat").checked) {
      const exterior = exteriorInput("guidedMotionHeatExterior", number);
      frame.heat_boundary = filmInput("guidedMotionHeat", number, exterior);
      if (exterior) frame.heat_exterior = exterior;
    } else if (replacing?.heat_boundary) {
      frame.heat_boundary = { ...replacing.heat_boundary };
      if (replacing.heat_exterior) frame.heat_exterior = buildMaterialExteriorExchange(replacing.heat_exterior);
    }
    if ($("guidedMotionCoverage").checked) {
      const exposed = $("guidedMotionExposedMode").value;
      if (!["adiabatic", "films"].includes(exposed)) throw Error("Choose adiabatic exposed cloth or declare its separate reservoir films for this endpoint.");
      const exterior = exteriorInput("guidedMotionCoverageExterior", number);
      const exposedExterior = exposed === "adiabatic" ? null : exteriorInput("guidedMotionExposedExterior", number);
      frame.coverage_boundary = filmInput("guidedMotionCoverage", number, exterior);
      frame.coverage_exposed_boundary = exposed === "adiabatic" ? null : filmInput("guidedMotionExposed", number, exposedExterior);
      if (exterior) {
        frame.coverage_exterior = exterior;
        frame.coverage_bare_boundary = filmInput("guidedMotionCoverageBare", number);
      }
      if (exposedExterior) frame.coverage_exposed_exterior = exposedExterior;
    } else if (replacing?.coverage_boundary) {
      frame.coverage_boundary = { ...replacing.coverage_boundary };
      if (Object.hasOwn(replacing, "coverage_exposed_boundary")) frame.coverage_exposed_boundary =
        replacing.coverage_exposed_boundary === null ? null : { ...replacing.coverage_exposed_boundary };
      for (const key of ["coverage_exterior", "coverage_exposed_exterior"]) {
        if (replacing[key]) frame[key] = buildMaterialExteriorExchange(replacing[key]);
      }
      if (replacing.coverage_bare_boundary) frame.coverage_bare_boundary = { ...replacing.coverage_bare_boundary };
    }
    const keyframes = guidedMotionKeyframes.slice(), index = replacing ? keyframes.indexOf(replacing) : -1;
    if (replacing && index < 0) throw Error("Choose a current keyframe to replace.");
    if (replacing) keyframes[index] = frame; else keyframes.push(frame);
    buildMaterialMotionRequest(guidedMotionInput(keyframes, false, false).motion);
    // Validate the new boundary independently so older endpoints can be filled explicitly one at a time.
    if ($("guidedMotionWind").checked || $("guidedMotionHeat").checked || $("guidedMotionCoverage").checked) {
      buildMaterialMotionRequest(guidedMotionInput([frame]).motion);
    }
    guidedMotionKeyframes.splice(0, guidedMotionKeyframes.length, ...keyframes);
    changedGuidedMotionDraft();
  } catch (e) { error(String(e.message || e)); }
}
async function guidedScenarioInput(includeCasePolicy = false) {
  const number = (id, label) => {
    const raw = $(id).value.trim();
    if (!raw || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
    return Number(raw);
  };
  const fitSource = $("guidedScenarioFitSource").value;
  if (!["file", "none"].includes(fitSource)) throw Error("Choose the original fit contract or explicitly request a numerical study without one.");
  const designFit = linkedDesignActive();
  const surface = $("guidedScenarioHeat").checked;
  const motionMode = guidedMotionMode(), materialStrain = $("guidedMaterialStrain").checked;
  const liquidMode = motionMode === "form" && $("guidedMotionHeat").checked ? ($("guidedMotionWaterMode").value || "none") : "none";
  const compression = motionMode === "form" && ($("guidedMotionHeat").checked || $("guidedMotionCoverage").checked) &&
    $("guidedMotionCompression").checked;
  if (!["none", ...guidedMotionLiquidSources.map(([mode]) => mode)].includes(liquidMode)) {
    throw Error("Choose no textile water, a direct policy, uncoupled alternatives or paired qualifications.");
  }
  const contactLoads = $("guidedContactLoads").checked;
  const transport = Object.fromEntries(guidedTransportSources.map(([key, id]) => [key, $(id).checked]));
  const coverageSource = guidedCoverageMode();
  if (transport.coverage && !["file", "form"].includes(coverageSource)) throw Error("Choose authored body/layer heat or the original coverage policy.");
  const vaporSource = guidedVaporSurfaceMode();
  if (transport.vaporSurface && !["file", "workbench"].includes(vaporSource)) throw Error("Choose original case vapor JSON or the selected section-3 vapor conditions.");
  if (!["none", "form", "file"].includes(motionMode)) throw Error("Choose no motion, authored endpoints or an original motion request.");
  const input = { allowNoFit: fitSource === "none", options: {
    spacing: number("guidedScenarioSpacing", "mesh spacing in millimetres"),
    sew_steps: number("guidedScenarioSewSteps", "sewing step count"),
    drape_steps: number("guidedScenarioDrapeSteps", "gravity step count"),
    step: number("guidedScenarioStep", "time step in seconds"),
    max_settle_steps: number("guidedScenarioSettle", "maximum additional settling steps"),
  }, maxMeshPoints: number("guidedScenarioMeshBudget", "mesh budget"),
    maxVertexFrames: number("guidedScenarioFrameBudget", "total vertex-frame budget") };
  const elasticHold = number("guidedScenarioElasticHold", "elastic hold window");
  if (elasticHold !== 0) input.options.elastic_hold_steps = elasticHold;
  if ($("guidedScenarioSelfContact").checked) {
    input.options.self_contact = { dhat: 0.001, thickness: 0.002, kappa: 100, mu: 0.4, eps_v: 0.001 };
  }
  if ($("guidedScenarioSubdivision").checked) {
    input.options.time_subdivision = {
      max_halvings: number("guidedScenarioSubdivisionHalvings", "maximum drape interval halvings"),
      max_trials: number("guidedScenarioSubdivisionTrials", "total drape-attempt allowance per alternative"),
    };
  }
  const scenarioStrategy = $("guidedScenarioNewtonStrategy").value;
  if (scenarioStrategy === "adaptive_ilu") {
    input.options.newton_strategy = { kind: "adaptive_ilu", pcg_iters: 64, max_shifts: 4 };
  } else if (scenarioStrategy === "trust_region") {
    input.options.newton_strategy = { kind: "trust_region_steihaug", initial_radius: 0.05, max_radius: 0.5, min_radius: 1e-12, cg_iters: 0 };
  } else if (scenarioStrategy === "nedo" || scenarioStrategy === "nedo_fixed") {
    const iterations = number("guidedScenarioNedoIterations", "scenario NeDO iterations");
    if (!Number.isSafeInteger(iterations) || iterations < 1 || iterations > 128) {
      throw Error("Scenario NeDO iterations must be a whole number from 1 to 128.");
    }
    input.options.newton_strategy = {
      kind: "nedo",
      iterations,
      polish: scenarioStrategy === "nedo_fixed" ? "fixed_iterations" : "projected_newton",
      truncation: "dat",
      inertial_predictor: true,
      monotone_guard: true,
    };
  } else if (scenarioStrategy !== "projected") {
    throw Error("Choose Projected Newton, Adaptive ILU-PCG, Trust-region Steihaug, NeDO, or NeDO fixed-budget for the scenario.");
  }
  const scenarioIntegrator = $("guidedScenarioIntegrator").value;
  if (scenarioIntegrator === "generalized_alpha") {
    input.options.integrator = {
      kind: "generalized_alpha",
      rho_inf: number("guidedScenarioRhoInf", "Generalized-α spectral radius rho_inf"),
    };
  } else if (scenarioIntegrator !== "implicit_euler") {
    throw Error("Choose Implicit Euler or Generalized-α time integration for the scenario.");
  }
  if ($("guidedScenarioStaticEquilibrium").checked) {
    const tolMm = number("guidedScenarioStaticTolMm", "static correction tolerance in millimetres");
    if (tolMm <= 0) throw Error("Static correction tolerance in millimetres must be positive.");
    input.options.static_equilibrium = {
      correction_tolerance_m: tolMm * 1e-3,
      max_newton_iterations: number("guidedScenarioStaticMaxNewton", "maximum static Newton iterations"),
    };
  }
  const scenarioRealism = readRealismControls("guidedScenario", input.options.spacing);
  if (scenarioRealism.self_stick_slip !== undefined && !input.options.self_contact) {
    throw Error("Cloth-cloth self stick-slip friction requires self-contact to be enabled.");
  }
  Object.assign(input.options, scenarioRealism);
  if (motionMode === "form") Object.assign(input, guidedMotionInput());
  if (compression) input.motionCompressionTarget = $("guidedMotionCompressionTarget").value || "transient_surface";
  if (motionMode === "file") input.maxMotionTrials = number("guidedScenarioMotionTrials", "case motion-attempt allowance");
  if (materialStrain) {
    input.materialStrain = guidedMaterialStrainInput();
  }
  if (contactLoads) input.contactLoads = guidedContactLoadsInput();
  if (transport.coverage && coverageSource === "form") input.coverage = guidedCoverageInput(number);
  // Both original files and every control are captured before starting a read.
  const policy = $("guidedScenarioPolicySource").value;
  if (includeCasePolicy && !["inherit", "snapshot", "file"].includes(policy)) throw Error("Choose the shared comparison, current guided goals or an original per-case policy.");
  let authoredComparison;
  if (includeCasePolicy && policy === "snapshot") {
    if (!guidedStudyMode()) throw Error("Select guided material comparisons before saving their current goals as a case policy.");
    const { requiredConsumers, allowMixedProtocols, ...comparison } = guidedComparisonInput(number);
    authoredComparison = JSON.stringify({ ...comparison, required_consumers: requiredConsumers, allow_mixed_protocols: allowMixedProtocols });
  }
  const directAmbientMode = liquidMode === "direct" ? ($("guidedMotionWaterAmbientMode").value || "none") : "none";
  if (liquidMode === "direct" && !["none", "constant", "intervals"].includes(directAmbientMode)) {
    throw Error("Choose retained, constant or per-interval ambient vapor exchange composition.");
  }
  let ambientIntervalSources = null;
  if (liquidMode === "direct" && directAmbientMode === "intervals") {
    if (!guidedMotionKeyframes.length) throw Error("Save motion keyframes before binding per-interval ambient vapor exchange.");
    ambientIntervalSources = guidedMotionKeyframes.map((frame, index) => {
      const bounds = motionIntervalBounds(index), entry = guidedMotionWaterAmbientIntervals.get(index);
      if (!entry || !bounds || entry.start_s !== bounds.start_s || entry.end_s !== bounds.end_s) {
        throw Error(`Bind an original ambient vapor exchange source for motion interval ${index + 1} (${bounds?.start_s ?? 0}–${frame.time_s} s).`);
      }
      return entry.raw;
    });
  }
  const entries = [...(fitSource === "file" ? [["fitSpec", "fit", "the original section-3 fit contract"]] : []),
    ...(surface ? [["surface", "heatConditions", "the selected section-3 sheet heat conditions"]] : []),
    ...(motionMode === "file" ? [["motion", "guidedMotionFile", "the original prescribed-motion request"]] : []),
    ...(compression ? [["motionCompression", "guidedMotionCompressionFile", "the qualified compression acquisition and interval controls"]] : []),
    ...guidedMotionLiquidSources.filter(([mode]) => liquidMode === mode).map(([, key, id, label]) => [key, id, label]),
    ...(liquidMode === "direct" && $("guidedMotionWaterMechanical").checked ?
      [["mechanical_coupling", "guidedMotionWaterMechanicsFile", "the independent mechanical liquid qualification"]] : []),
    ...(liquidMode === "direct" && $("guidedMotionWaterSupply").checked ?
      [["supply", "guidedMotionWaterSupplyFile", "the original liquid delivery policy"]] : []),
    ...(liquidMode === "direct" && $("guidedMotionWaterDonor").checked ?
      [["finite_reservoir", "guidedMotionWaterDonorFile", "the original finite liquid donor"]] : []),
    ...(liquidMode === "direct" && directAmbientMode === "constant" ?
      [["ambient_exchange", "guidedMotionWaterAmbientFile", "the original constant ambient vapor exchange boundary"]] : []),
    ...guidedTransportSources.filter(([key]) => transport[key] && (key !== "coverage" || coverageSource === "file")).map(([key, , file, label]) =>
      [key, key === "vaporSurface" && vaporSource === "workbench" ? "vaporSurfaceConditions" : file, label]),
    ...(includeCasePolicy && policy === "file" ? [["comparison", "guidedScenarioComparison", "the original case comparison policy"]] : [])];
  const budget = 16 * 1024 * 1024; let total = 0;
  if (ambientIntervalSources) {
    for (const raw of ambientIntervalSources) {
      total += new Blob([raw]).size;
      if (total > budget) throw Error("Guided scenario source files exceed 16 MiB combined; no source was read.");
    }
  }
  const retained = entries.map(([key, id, label]) => {
    const original = id === "fit" ? selectedFitSource() : Object.hasOwn(sheetConditionForms, id) ? sheetConditionsSource(id) : roundFiles.has(id) ? roundFiles.get(id) : $(id).files[0];
    if (!original) throw Error(`Choose ${label} first.`);
    const size = typeof original === "string" ? new Blob([original]).size : original.size;
    if (key === "fitSpec" && designFit && size > 256 * 1024) throw Error("Guided alteration fit contract exceeds 256 KiB; no source was read.");
    total += size;
    if (total > budget) throw Error("Guided scenario source files exceed 16 MiB combined; no source was read.");
    return { key, original };
  });
  let decodedBytes = ambientIntervalSources ? ambientIntervalSources.reduce((sum, raw) => sum + new Blob([raw]).size, 0) : 0;
  const sources = await Promise.all(retained.map(async ({ key, original }) => {
    const raw = typeof original === "string" ? original : new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(await original.arrayBuffer());
    decodedBytes += new Blob([raw]).size;
    if (decodedBytes > budget) throw Error("Guided scenario sources exceed 16 MiB combined.");
    return [key, raw];
  }));
  const liquidFields = [...guidedMotionLiquidSources.map(([, key]) => key), "mechanical_coupling", "supply", "finite_reservoir", "ambient_exchange"];
  const { comparison, ...fragments } = Object.fromEntries(sources.filter(([key]) => !liquidFields.includes(key)));
  if (liquidMode !== "none") {
    input.motionLiquid = Object.fromEntries(sources.filter(([key]) => liquidFields.includes(key)));
    if (ambientIntervalSources) input.motionLiquid.ambient_exchange_by_interval = ambientIntervalSources;
  }
  const request = buildMaterialScenarioRequest({ ...input, ...fragments });
  const retainedMotion = motionMode === "file" ? JSON.parse(fragments.motion) : input.motion;
  const motionVaporHistory = retainedMotion?.vapor_coverage_history != null;
  const motionWetFilm = retainedMotion?.vapor_coverage_history?.wet_film != null;
  const transientSurface = retainedMotion?.transient_surface != null;
  const textileWater = input.motionLiquid !== undefined || hasTextileWaterPolicy(retainedMotion?.transient_surface);
  const textileWaterMechanics = hasTextileWaterMechanicsPolicy(input.motionLiquid ?? retainedMotion?.transient_surface);
  const transientCoverage = retainedMotion?.transient_coverage != null;
  return { request,
    context: { drape: true, surface, motion: motionMode !== "none", materialStrain, contactLoads, ...transport,
      motionVaporHistory, motionWetFilm, transientSurface, textileWater, textileWaterMechanics, transientCoverage },
    ...((comparison ?? authoredComparison) === undefined ? {} : { comparison: comparison ?? authoredComparison }) };
}
function showGuidedScenarioDrafts() {
  const parent = $("guidedScenarioCases"); parent.replaceChildren(); guidedScenarioButtons.length = 0;
  let frames = 0, motionTrials = 0;
  for (const [index, item] of guidedScenarioDrafts.entries()) {
    const value = JSON.parse(item.scenario); frames += value.max_vertex_frames;
    if (value.motion) motionTrials += value.max_motion_trials;
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${item.key}: ${value.options.sew_steps} sewing + ${value.options.drape_steps} gravity steps, ` +
      (value.options.elastic_hold_steps > 0 ? `elastic hold ${value.options.elastic_hold_steps} steps; ` : "") +
      (value.options.time_subdivision ? `${value.options.time_subdivision.max_trials} drape attempts per alternative, ` +
        `up to ${value.options.time_subdivision.max_halvings} halvings; ` : "") +
      (value.options.newton_strategy ? `Newton solver ${value.options.newton_strategy.kind}; ` : "") +
      (value.options.integrator ? `integrator ${value.options.integrator.kind}${value.options.integrator.rho_inf !== undefined ? ` (ρ∞=${value.options.integrator.rho_inf})` : ""}; ` : "") +
      (value.options.static_equilibrium ? `static equilibrium (${value.options.static_equilibrium.correction_tolerance_m * 1e3} mm, ${value.options.static_equilibrium.max_newton_iterations} iters); ` : "") +
      (value.options.bending_model && value.options.bending_model !== "quadratic" ? `bending ${value.options.bending_model}; ` : "") +
      (value.options.compression_model && value.options.compression_model !== "axis_aligned" ? `compression ${value.options.compression_model}; ` : "") +
      (value.options.damping ? `damping${Array.isArray(value.options.damping.air_drag?.air_velocity_m_s) ? ` (wind [${value.options.damping.air_drag.air_velocity_m_s.join(", ")}] m/s)` : ""}; ` : "") +
      (value.options.adaptive_barrier ? "adaptive barrier; " : "") +
      (value.options.stick_slip ? `stick-slip (μs=${value.options.stick_slip.mu_s}, μk=${value.options.stick_slip.mu_k}); ` : "") +
      (value.options.self_stick_slip ? `self stick-slip (μs=${value.options.self_stick_slip.mu_s}, μk=${value.options.self_stick_slip.mu_k}); ` : "") +
      (value.options.mesh ? `adaptive mesh; ` : "") +
      (value.options.construction ? "hem/seam construction; " : "") +
      (value.options.start_self_repulsion ? `start self-repulsion (${value.options.start_self_repulsion.min_separation_m * 1e3} mm${value.options.start_self_repulsion.max_candidate_checks !== undefined ? `, max ${value.options.start_self_repulsion.max_candidate_checks} checks` : ""}); ` : "") +
      `${value.max_vertex_frames} vertex-frames; ${value.surface ? "retained sheet heat" : "no sheet heat"}; ` +
      (value.motion ? `${value.motion.keyframes.length} motion endpoints, ${value.max_motion_trials} motion attempts; ` : "static pose; ") +
      (value.motion?.max_cloth_turn_deg != null ? `cloth turn limit ${value.motion.max_cloth_turn_deg}° per substep · ` : "") +
      (value.motion?.carry_radius_m != null ? `carried Newton start within ${value.motion.carry_radius_m * 1000} mm; ` : "") +
      (value.motion?.source_pose_sampling ? `source body poses at most ${value.motion.source_pose_sampling.max_step_s} s apart, ` +
        `${value.motion.source_pose_sampling.max_segments} source segments allowed; ` : "") +
      `${value.material_strain ? `directional strain on ${value.material_strain.regions ?
        `${value.material_strain.regions.length} named regions (${value.material_strain.regions.map(region => `${region.id} on ${region.instance}`).join(", ")})` :
        value.material_strain.instances?.join(", ") || "all retained instances"}, ${value.material_strain.max_triangle_samples} triangle-samples` : "no directional strain request"}; ` +
      `${value.contact_loads ? `body contact loads on ${value.contact_loads.regions?.map(region => `${region.id} on ${region.instance}`).join(", ") || value.contact_loads.instances?.join(", ") || "all retained instances"}, ${value.contact_loads.max_vertex_samples} vertex-samples and ${value.contact_loads.max_pair_evaluations} pair evaluations` : "no body contact-load request"}; ` +
      `${value.coverage ? "retained steady body/layer heat" : "no steady body/layer heat"}; ` +
      `${value.vapor_surface ? "retained independent-sheet vapor" : "no sheet vapor"}; ` +
      `${value.vapor_coverage ? "retained covered-body vapor" : "no covered-body vapor"}; ` +
      `${value.motion?.air_velocity_schedule_m_s ? `${value.motion.air_velocity_schedule_m_s.length} prescribed wind intervals` : "no interval wind schedule"}; ` +
      `${value.motion?.vapor_coverage_history ? "requested complete-motion vapor history" : "no motion vapor history"}; ` +
      `${value.motion?.vapor_coverage_history?.wet_film != null ? "retained finite body-water policy" : "no body-water inventory"}; ` +
      `${value.motion?.transient_surface ? "retained independent-sheet heat history" : "no sheet heat history"}; ` +
      [["transient_surface", "sheet heat"], ["transient_coverage", "body/layer heat"]].map(([consumer, label]) => {
        const pressure = value.motion?.[consumer]?.prescribed_compression;
        const regional = pressure?.schema === "ftx-motion-surface-compression/4";
        const bindings = regional ? Object.values(pressure.regions || {}).map(region => region.binding) : Object.values(pressure?.bindings || {});
        return pressure ? `retained pressure-conditioned ${label}; ` +
          (regional ? `${bindings.length} independent compression regions; ` : "") +
          (["ftx-motion-surface-compression/2", "ftx-motion-surface-compression/3", "ftx-motion-surface-compression/4"].includes(pressure.schema) ?
            `${bindings.reduce((sum, binding) =>
              sum + (Array.isArray(binding?.branch_changes) ? binding.branch_changes.filter(change => change !== null).length : 0), 0)} acquired branch changes; ` : "") : "";
      }).join("") +
      `${value.motion?.transient_coverage ? "retained moving body/layer heat history" : "no moving body/layer heat history"}; ` +
      `${hasTextileWaterPolicy(value.motion?.transient_surface) ? "retained textile-water heat policy" : "no textile-water policy"}; ` +
      `${item.comparison && JSON.parse(item.comparison) !== null ? "retained case comparison" : "shared comparison at run time"}.`;
    row.append(label);
    const action = (title, handler, unavailable = false, replace = false) => {
      const button = document.createElement("button"); button.type = "button"; button.textContent = title; button.onclick = handler;
      guidedScenarioButtons.push({ button, unavailable, replace }); row.append(button);
    };
    action(`Replace ${item.key} from current controls`, () => freezeGuidedScenarioCase(item), false, true);
    action(`Move ${item.key} earlier`, () => {
      const i = guidedScenarioDrafts.indexOf(item);
      if (i <= 0) return;
      [guidedScenarioDrafts[i - 1], guidedScenarioDrafts[i]] = [guidedScenarioDrafts[i], guidedScenarioDrafts[i - 1]];
      changedGuidedScenarioDrafts();
    }, index === 0);
    action(`Move ${item.key} later`, () => {
      const i = guidedScenarioDrafts.indexOf(item);
      if (i < 0 || i + 1 >= guidedScenarioDrafts.length) return;
      [guidedScenarioDrafts[i], guidedScenarioDrafts[i + 1]] = [guidedScenarioDrafts[i + 1], guidedScenarioDrafts[i]];
      changedGuidedScenarioDrafts();
    }, index + 1 === guidedScenarioDrafts.length);
    action(`Remove case ${item.key}`, () => {
      const i = guidedScenarioDrafts.indexOf(item);
      if (i >= 0) { guidedScenarioDrafts.splice(i, 1); changedGuidedScenarioDrafts(); }
    });
    parent.append(row);
  }
  $("guidedScenarioCaseCount").textContent = guidedScenarioDrafts.length ?
    `${guidedScenarioDrafts.length} of 8 named cases saved; ${frames} of 64000000 vertex-frames and ${motionTrials} of 32768 motion attempts allocated. Only saved cases run in named-case mode.` :
    "No named cases saved. Configure a scenario, give it a name and save it before comparing.";
}
function changedGuidedScenarioDrafts() {
  guidedScenarioDraftSource = {};
  showGuidedScenarioDrafts(); refreshGuidedDesignCases();
  invalidate(["scenario", "scenarioDraft"], true);
}
async function freezeGuidedScenarioCase(replacing = null) {
  if (!ready || pending || !source || !guidedMatrixMode()) return;
  const id = ++sequence; pending = { id, op: "scenarioDraft" }; $("error").hidden = true;
  $("status").textContent = "Saving the exact named-case inputs…"; controls();
  try {
    const key = replacing ? replacing.key : $("guidedScenarioCaseName").value;
    if (!key.trim() || new Blob([key]).size > 128) throw Error("Give the case a nonempty name of at most 128 UTF-8 bytes.");
    const index = replacing ? guidedScenarioDrafts.indexOf(replacing) : -1;
    if ((replacing && index < 0) || (!replacing && (guidedScenarioDrafts.length >= 8 || guidedScenarioDrafts.some(item => item.key === key)))) {
      throw Error("Save at most eight uniquely named cases; use Replace to update an existing case.");
    }
    const maxEvaluations = guidedMatrixAllowance(), retained = guidedScenarioDrafts.slice();
    const snapshot = await guidedScenarioInput(true);
    if (pending?.id !== id) return;
    const item = { key, scenario: snapshot.request, ...(snapshot.comparison === undefined ? {} : { comparison: snapshot.comparison }) };
    if (replacing) retained[index] = item; else retained.push(item);
    buildMaterialScenarioMatrixRequest({ maxEvaluations, cases: retained });
    pending = null; guidedScenarioDrafts.splice(0, guidedScenarioDrafts.length, ...retained);
    if (!replacing) $("guidedScenarioCaseName").value = "";
    changedGuidedScenarioDrafts(); $("status").textContent = `Saved ${key} with its original inputs.`;
  } catch (e) {
    if (pending?.id !== id) return;
    pending = null; error(String(e.message || e)); $("status").textContent = "Case not saved; existing cases are unchanged."; controls();
  }
}
function showCombinations() {
  const parent = $("combinationGroups"); parent.replaceChildren();
  let count = combinationGroups.size ? 1 : 0;
  for (const [key, group] of [...combinationGroups].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)) {
    count *= group.choices.size;
    const heading = document.createElement("p");
    heading.textContent = `${key} — ${group.target.scope === "default" ? "Pattern default" : group.target.ids.join(", ")}`;
    parent.append(heading);
    for (const [choice, selection] of group.choices) {
      const row = document.createElement("div"), label = document.createElement("span"), remove = document.createElement("button");
      label.textContent = `${choice}: ${JSON.parse(selection).id} `; remove.textContent = `Remove ${choice}`;
      remove.onclick = () => {
        group.choices.delete(choice);
        if (!group.choices.size) combinationGroups.delete(key);
        showCombinations(); invalidate(["study", "scenario"]);
      };
      row.append(label, remove); parent.append(row);
    }
  }
  $("combinationCount").textContent = count ? `${count} complete material combination${count === 1 ? "" : "s"}; limit 32.` : "No material choices added.";
}
async function studyInput(scenarioRead) {
  if (guidedStudyMode()) return guidedStudyInput(scenarioRead);
  const raw = await read("studyRequest");
  if (!$("combinationMode").checked) return raw;
  const policy = JSON.parse(raw);
  if (!policy || typeof policy !== "object" || Array.isArray(policy)
    || !["ftx-material-study/1", "ftx-design-study/1"].includes(policy.schema)) {
    throw Error("Combination mode needs an ftx-material-study/1 or ftx-design-study/1 policy object.");
  }
  if (["variants", "screened", "combinations"].some(key => Object.hasOwn(policy, key))) {
    throw Error("In combination mode, the study policy must omit variants, screened and combinations. Turn off combination mode to use a complete study file.");
  }
  if (!combinationGroups.size) throw Error("Add material choices before running combinations.");
  const groups = [...combinationGroups].map(([key, group]) => {
    const choices = [...group.choices].map(([choice, selection]) => `{"key":${JSON.stringify(choice)},"selection":${selection}}`);
    return `{"key":${JSON.stringify(key)},"target":${JSON.stringify(group.target)},"choices":[${choices.join(",")}]}`;
  });
  let interfaces = "";
  if (has("combinationInterfaces")) {
    const pairs = await read("combinationInterfaces");
    if (!Array.isArray(JSON.parse(pairs))) throw Error("The combination interface pool must be a JSON list.");
    interfaces = `,"interfaces":${pairs}`;
  }
  // Insert authored fields without reserializing source-bound quantities, policies or selections.
  return `${raw.trim().slice(0, -1)},"combinations":{"groups":[${groups.join(",")}]${interfaces}}}`;
}
function resetInterfaces() {
  clear(["stagedInterfaces"]);
  ++interfaceRead; interfaceChange = null; interfaceReady = true;
  $("interfacesFile").value = "";
  $("interfacesSummary").textContent = "Keep the original pattern's interface evidence.";
}
function resetElastic() {
  elasticChange = null;
  $("elasticSummary").textContent = elasticTargetIds.length ? "Keep the original pattern's finished elastic bands." :
    "List authored casings before staging a finished band.";
}
async function prepareStudyMessage(msg, id) {
  if (!sourceText) throw Error("Load the original pattern first.");
  // Saving and running share one request assembly; alternatives start at the original pattern.
  msg.pattern = sourceText;
  if (outfit) msg.outfit = { ...outfit };
  const onBody = msg.type === "study" && studyUsesBody();
  const scenarioRead = msg.type === "scenario" ? scenarioInput() : undefined;
  const [study, scenario] = await Promise.all([studyInput(scenarioRead), scenarioRead]);
  if (pending?.id !== id) return;
  msg.studyRequest = study;
  if (msg.type === "study") msg.onBody = onBody;
  if (msg.type === "scenario" || onBody) {
    if (msg.type === "scenario") msg.scenarioRequest = scenario.request;
    msg.measurements = await studyBodyInput(msg);
    if (pending?.id !== id) return;
    msg.bytes = await read("body", true);
  }
}
async function studyBinaryIdentity(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return { sha256: Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join(""),
    byte_length: bytes.byteLength };
}
async function saveStudyInputs(op) {
  if (pending) return;
  clear(["studySave"]);
  const id = ++sequence; pending = { id, op }; $("error").hidden = true;
  $("status").textContent = "Preparing complete study inputs…"; controls();
  try {
    const msg = { type: op };
    await prepareStudyMessage(msg, id);
    if (pending?.id !== id) return;
    const weights = op === "scenario" && scenarioNeedsNedo(msg.scenarioRequest) ? await readLocalNedoWeights() : undefined;
    if (pending?.id !== id) return;
    const [model, nedoWeights] = await Promise.all([
      msg.bytes ? studyBinaryIdentity(msg.bytes) : undefined,
      weights ? studyBinaryIdentity(weights) : undefined,
    ]);
    if (pending?.id !== id) return;
    delete msg.bytes;
    const raw = buildWorkbenchStudyBundle(msg, model, nedoWeights);
    link("studySave", $("studySaveFiles"), { name: "workbench-study.json", text: raw, mime: "application/json" });
    studySavedFor = op; pending = null;
    $("studySaveStatus").textContent = "Complete inputs are ready to download. No evaluation was run. Keep the matching body model and any requested NeDO weights separately.";
    $("status").textContent = "Study inputs prepared; download workbench-study.json to keep them."; controls();
  } catch (e) {
    if (pending?.id !== id) return;
    pending = null; error(String(e.message || e)); $("status").textContent = "Study inputs could not be saved."; controls();
  }
}
function forgetSavedStudy() {
  ++savedStudyRead; savedStudy = null;
  $("savedStudyFile").value = "";
  clear(["savedStudy"]); $("savedStudySummary").textContent = "No saved study loaded.";
}
function showSavedStudy() {
  clear(["savedStudy"]);
  const request = savedStudy.request, parent = $("savedStudyFiles");
  const sourceFile = (name, raw) => {
    if (raw !== undefined) link("savedStudy", parent, { name, text: raw, mime: "application/json" });
  };
  sourceFile("pattern.json", request.pattern); sourceFile("study-request.json", request.studyRequest);
  sourceFile("scenario-request.json", request.scenarioRequest); sourceFile("body-input.json", request.measurements);
  sourceFile("primary-measurements.json", request.measurementPrimary);
  sourceFile("accepted-body-fit.json", request.measurementAcceptedFit);
  if (request.measurementSources !== undefined) JSON.parse(request.measurementSources).forEach((raw, index) =>
    sourceFile(`additional-measurements-${index + 1}.json`, raw));
  if (request.outfit) {
    sourceFile("outfit-request.json", request.outfit.request_json);
    sourceFile("outfit-composition.json", request.outfit.composition_json);
  }
  $("savedStudySummary").textContent = `Frozen ${request.type === "scenario" ? "scenario" : "manufacturing"} study loaded. ` +
    "Run saved study uses these exact inputs independently of the form drafts. " + (savedStudy.body_model ?
      `Select the original body model (${savedStudy.body_model.byte_length} bytes; SHA-256 ${savedStudy.body_model.sha256}) before running.` :
      "No body model is required.") + (savedStudy.nedo_weights ?
      ` Select the original NeDO weights (${savedStudy.nedo_weights.byte_length} bytes; SHA-256 ${savedStudy.nedo_weights.sha256}) in section 3 before running.` : "");
}
async function reopenStudy() {
  const file = $("savedStudyFile").files[0];
  if (!file) return;
  invalidate(["study", "scenario"]);
  const revision = ++savedStudyRead, id = ++sequence;
  pending = { id, op: "studyImport" }; $("status").textContent = "Reading saved study inputs…"; controls();
  try {
    if (file.size > MAX_WORKBENCH_STUDY_BYTES) throw Error("Saved study exceeds 128 MiB.");
    const bytes = await file.arrayBuffer();
    if (pending?.id !== id || revision !== savedStudyRead) return;
    if (bytes.byteLength > MAX_WORKBENCH_STUDY_BYTES) throw Error("Saved study exceeds 128 MiB.");
    const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    const bundle = parseWorkbenchStudyBundle(raw), data = parsePattern(bundle.request.pattern);
    const ids = new Set();
    for (const piece of data.pieces) {
      if (!piece || typeof piece.id !== "string" || !piece.id.trim() || ids.has(piece.id)) {
        throw Error("Saved pattern needs unique, nonempty source piece identifiers.");
      }
      ids.add(piece.id);
    }
    const garments = bundle.request.outfit ? JSON.parse(bundle.request.outfit.composition_json).garments : [];
    if (!Array.isArray(garments) || (bundle.request.outfit && (garments.length < 2 || garments.length > 16)) ||
        garments.some(garment => !garment || typeof garment.id !== "string" ||
        !garment.id.trim() || !garment.pieces || typeof garment.pieces !== "object" || Array.isArray(garment.pieces) ||
        Object.values(garment.pieces).some(piece => typeof piece !== "string" || !ids.has(piece)))) {
      throw Error("Saved outfit composition needs 2–16 garments referring to the retained pattern's source pieces.");
    }
    // Validate everything needed by the UI before replacing any working pattern or saved snapshot.
    pending = null; clearRoundSources(); resetPatternInput(); $("patternFile").value = "";
    installPattern(bundle.request.pattern, file.name || "Saved study pattern", garments, data);
    outfit = bundle.request.outfit || null;
    if (outfit) $("selfContact").checked = true;
    $("studyMode").value = "file"; $("combinationMode").checked = false;
    for (const name of ["studyRequest", "scenarioRequest", "scenarioBody"]) $(name).value = "";
    savedStudy = bundle; showSavedStudy();
    $("status").textContent = "Saved study opened. Review its original sources, then choose Run saved study."; controls();
  } catch (e) {
    if (pending?.id !== id || revision !== savedStudyRead) return;
    pending = null; error(String(e.message || e)); $("status").textContent = "Saved study refused; the current pattern and saved study were retained."; controls();
  }
}
async function runSavedStudy() {
  if (!ready || pending || !savedStudy) return;
  const bundle = savedStudy, op = bundle.request.type, id = ++sequence;
  clear([op]); pending = { id, op, savedReplay: true }; $("error").hidden = true;
  $("status").textContent = "Checking saved study inputs…"; controls();
  try {
    const msg = { ...bundle.request, request: id };
    if (bundle.body_model) {
      msg.bytes = await read("body", true);
      if (pending?.id !== id || savedStudy !== bundle) return;
      if (msg.bytes.byteLength !== bundle.body_model.byte_length) throw Error("Choose the original body model: its byte length differs from the saved study.");
      const model = await studyBinaryIdentity(msg.bytes);
      if (pending?.id !== id || savedStudy !== bundle) return;
      if (model.sha256 !== bundle.body_model.sha256) throw Error("Choose the original body model: its SHA-256 differs from the saved study.");
    }
    if (bundle.nedo_weights) {
      msg.nedoWeights = await readLocalNedoWeights();
      if (pending?.id !== id || savedStudy !== bundle) return;
      if (msg.nedoWeights.byteLength !== bundle.nedo_weights.byte_length) throw Error("Choose the original NeDO weights: their byte length differs from the saved study.");
      const weights = await studyBinaryIdentity(msg.nedoWeights);
      if (pending?.id !== id || savedStudy !== bundle) return;
      if (weights.sha256 !== bundle.nedo_weights.sha256) throw Error("Choose the original NeDO weights: their SHA-256 differs from the saved study.");
    }
    const transfer = [];
    if (msg.bytes) transfer.push(msg.bytes);
    if (msg.nedoWeights) transfer.push(msg.nedoWeights);
    worker.postMessage(msg, transfer);
    $("status").textContent = "Running the saved study with its exact original inputs…";
  } catch (e) {
    if (pending?.id !== id) return;
    pending = null; error(String(e.message || e)); $("status").textContent = "Saved study refused; no current result published."; controls();
  }
}
async function execute(op, studio = null, originalCrossing = "") {
  if (!ready || pending) return;
  if (op === "pressure") withdrawPressure();
  if (op === "bind") clear(["bind", ...boundOperations]);
  else if (op === "benchTrio") clear(["benchTrio", "study", "scenario"]);
  else if (op === "fold") {
    clear(["fold", "heat", "vaporSurface", "coverage"]);
    if (originalCrossing) showFoldCrossing(originalCrossing);
  }
  else if (sections.has(op)) clear([op]);
  if (selectionOperations.includes(op) && !(op === "calibrate" && $("calibrationMode").value === "friction_pair")) {
    if (op !== "linearizeOrigin") resetOriginSource();
    else if (originSource) { $("selection").value = originSource.selectionJson; invalidateThermalSelection(); }
    ++selectionRead; preparedBy = null; inspected = null; $("detail").textContent = ""; $("capabilities").replaceChildren();
  }
  const id = ++sequence; pending = { id, op, studio }; $("error").hidden = true;
  $("status").textContent = `Running ${op}…`; controls();
  try {
    const msg = { type: op, request: id };
    if (op === "thermalSteady" || op === "thermalHistory") pending.coupon = couponPlan(op);
    if (op === "catalog") msg.query = $("query").value;
    else if (op === "inspect") msg.selection = $("selection").value;
    else if (op === "linearizeOrigin") msg.originRequest = originRequest();
    else if (op === "thermalSteady") msg.steadyRequest = steadySource() === "file" ?
      await thermalFile("steadyRequest", pending) : steadyLayerRequest();
    else if (op === "thermalPoint") {
      if (!$("thermalPointTemperature").value.trim() || !Number.isFinite(Number($("thermalPointTemperature").value))) throw Error("Supply a finite material temperature in degrees Celsius.");
      msg.selection = $("selection").value; msg.temperatureC = Number($("thermalPointTemperature").value);
    }
    else if (op === "thermalHistory") {
      if ($("thermalFromReverse").checked) {
        if (!historyReference?.reversible) throw Error("Keep a multilayer heating history first.");
        msg.thermalRequest = historyReference.frozen;
        msg.reverseThermalLayers = true;
      } else msg.thermalRequest = $("thermalFromPoint").checked || $("thermalFromSteady").checked ?
        authoredHistoryRequest() : await thermalFile("thermalRequest", pending);
      if ($("thermalRefine").checked) {
        msg.refine = true;
        if (pending?.id === id && pending.coupon) {
          const { cell, quantity, steps } = pending.coupon;
          const meter = historyMeter(quantity);
          msg.sensor = meter ? { [meter.flux ? "flux" : "power"]: quantity, steps } : { cell, steps };
        }
      }
    }
    else if (op === "bodyCheck") {
      if (!has("measurements") && (photoEvidence || photoTransfer || photoProblem || $("supplementalFiles").files.length)) throw Error("Choose primary measurements before adding evidence.");
      msg.measurements = has("measurements") ? await measurementInput(msg) : "{}";
      if (has("bodyFitFile")) {
        if (!$("bodyFitConsent").checked) throw Error("Associate the accepted fit with this wearer before checking.");
        msg.bodyFit = await read("bodyFitFile"); msg.bodyFitConsent = true;
      }
      if (!has("measurements") && !has("bodyFitFile")) throw Error("Choose measurements or an associated accepted fit before checking.");
      msg.bytes = await read("body", true);
    }
    else if (op === "garmentcode") {
      msg.source = await readGarmentcode("garmentcodeSource");
      if (has("garmentcodeAnnotations")) msg.annotations = await readGarmentcode("garmentcodeAnnotations");
      else msg.annotations = circularArcAnnotations();
    }
    else if (op === "bind") {
      if (!interfaceReady) throw Error("Load a valid replacement interface list or choose Keep original interfaces.");
      msg.pattern = sourceText; msg.changes = changes();
    }
    else if (op === "elasticTargets") {
      if (!sourceText) throw Error("Load the original pattern before listing its authored elastic casings.");
      msg.pattern = sourceText;
    }
    else if (op === "stageElastic") {
      if (!sourceText || !inspected || !interfaceReady) throw Error("Load the garment, inspect a finished band and retain valid pending assignments first.");
      const targets = Array.from($("elasticInstances").selectedOptions, option => option.value);
      if (!targets.length || targets.some(instance => !elasticTargetIds.includes(instance))) {
        throw Error("Select at least one authored physical casing instance from the current pattern.");
      }
      msg.pattern = sourceText; msg.changes = changes(); msg.selection = inspected; msg.targets = JSON.stringify(targets);
    }
    else if (op === "stageInterface") {
      if (!sourceText || !interfaceReady || !calibratedPair) throw Error("Load the garment, retain valid interface edits and identify a current contact pair first.");
      msg.pattern = sourceText; msg.changes = changes();
      msg.interfaceJson = calibratedPair.json; msg.replaceExisting = $("replaceCalibratedInterface").checked;
    }
    else if (op === "pressure") {
      msg.compressionLayer = $("compressionLayer").value;
      msg.compressionRequest = pressureSource?.raw ?? await read("compressionRequest");
      if (pressureSource && $("pressureChoice").value !== "original") {
        msg.pressurePa = $("pressureChoice").value === "custom" ?
          finiteField("pressureTarget", "target pressure in Pa") : finiteField("pressureChoice", "sample pressure in Pa");
      }
    }
    else if (op === "treatment") {
      msg.pattern = bound?.pattern_json || sourceText;
      msg.treatmentRequest = await read("treatmentRequest");
    }
    else if (op === "vapor") msg.vaporRequest = await read("vaporRequest");
    else if (op === "microclimate") msg.microclimateRequest = microclimateMode() === "form" ? guidedMicroclimateRequest() : await read("microclimateRequest");
    else if (op === "lowerVisco") msg.viscoRequest = viscoMode() === "form" ? guidedViscoRequest() : await read("viscoRequest");
    else if (op === "calibrate") {
      msg.calibrationMode = $("calibrationMode").value;
      msg.allowEstimates = $("calibrationEstimates").checked;
      msg.calibrationRequest = await read("calibrationRequest");
      if (msg.calibrationMode === "relaxation" && $("compareRecovery").checked) {
        msg.calibrationRequest = recoveryComparisonRequest(msg.calibrationRequest);
      }
    }
    else if (["stripAcquisition", "stripExperiment", "stripHistory", "cylinderExperiment", "stripFit", "cylinderFit"].includes(op)) msg.stripRequest = await read(`${op}Request`);
    else if (op === "benchKit" || op === "benchCheckDesign") {
      const preset = $("benchKitPreset")?.value || "";
      msg.benchRequest = preset === "specimen" ?
        buildBenchKitRequest(Object.fromEntries(KIT_FIELDS.map(key => [key, $("kit" + key).value]))) :
        preset ? JSON.stringify({ preset }) : await read(`${op}Request`);
      const finite = $("kitFinite").checked;
      if (op === "benchKit" && preset !== "plan-25-trio" && (finite || $("kitRollWidth").value.trim())) {
        const mm = key => {
          const raw = $("kit" + key).value.trim();
          return /^(?:\d+\.?\d*|\.\d+)$/.test(raw) ? Number(raw) : null;
        };
        msg.layout = {width:mm("RollWidth"), gap:mm("RollGap"), margin:mm("RollMargin"), today:new Date().toISOString().slice(0,10),
          stock:finite ? {id:$("kitStockId").value.trim(), length:mm("StockLength"), step:mm("StockStep")} : null};
      }
    }
    else if (op === "benchIngest") {
      if (benchObservationMode() === "form") {
        msg.benchRequest = buildBenchObservations(benchObservationSource, benchObservationFields(), { confirmed:$("benchObservedConsent").checked });
        if (benchObservationSource.partner?.selectionJson) {
          msg.benchPartner = benchObservationSource.partner.selectionJson;
          msg.benchAdmitPair = $("benchAdmitPair").checked;
        }
      } else msg.benchRequest = await read("benchIngestRequest");
    }
    else if (op === "benchTrio") await prepareBenchTrio(msg);
    else if (exchangeOps.includes(op)) {
      const request = pending;
      if ($("exchangeSource").value === "file") {
        const file = $("exchangeReport").files[0];
        if (!file) throw Error("Choose a saved sim_report.json first.");
        msg.report = await read("exchangeReport", false, report => {
          request.exchange = { label: "Saved drape · " + file.name, ...exchangeStatus(report) };
        });
        if (pending !== request) return;
      } else {
        if (!drape) throw Error("Re-drape the current material first.");
        msg.report = drape.raw;
        request.exchange = { label: "Current workbench drape", ...drape.status };
        if (outfit) { msg.outfit = outfit; msg.pattern = bound.pattern_json; }
      }
      const conditionId = op === "heat" ? "heatConditions" : op === "vaporSurface" ? "vaporSurfaceConditions" : "coverageConditions";
      const authored = op === "coverage" ? null : sheetConditionsSource(conditionId);
      msg.conditions = typeof authored === "string" ? authored : await read(conditionId);
      if (op === "coverage") {
        msg.map = await read("map");
        if (has("coverageBridges")) msg.thermalBridges = await read("coverageBridges");
      }
    }
    else if (op === "screen") msg.screenRequest = guidedScreenMode() ?
      buildMaterialScreenRequest(guidedScreenInput()) : await read("screenRequest");
    else if (op === "study" || op === "scenario") {
      await prepareStudyMessage(msg, id);
      if (pending?.id !== id) return;
      if (op === "scenario" && scenarioNeedsNedo(msg.scenarioRequest)) {
        msg.nedoWeights = await readLocalNedoWeights();
        if (pending?.id !== id) return;
      }
    }
    else {
      if (!bound) throw Error("Bind the current materials first.");
      msg.pattern = bound.pattern_json;
      if (op === "fold" || op === "exports") { msg.measurements = await measurementInput(msg); msg.fit = await read("fit"); }
      if (op === "fold") {
        if ($("drapeLegFraction").value.trim() === "" || $("maxSettleSteps").value.trim() === "") {
          throw Error("Supply a leg fraction and maximum extra settling steps.");
        }
        const skinning = $("drapeSkinning").value;
        if (!["lbs", "dqs"].includes(skinning)) throw Error("Choose lbs or dqs skinning.");
        const handCollider = $("drapeHands").value;
        if (!["convex", "wrist", "palm", "knuckle", "full"].includes(handCollider)) throw Error("Choose convex, wrist, palm, knuckle or full hand collider.");
        const footCollider = $("drapeFeet")?.value ?? "convex";
        if (!["convex", "ankle"].includes(footCollider)) throw Error("Choose convex or ankle foot collider.");
        const handPose = $("drapeHandPose")?.value ?? "open";
        if (!["open", "tucked"].includes(handPose)) throw Error("Choose open or tucked hand pose.");
        const thumbPose = drapeThumbPose();
        const armPose = drapeArmPose();
        msg.legs = $("drapeLegs").value;
        msg.legFraction = Number($("drapeLegFraction").value);
        const hip = drapeHipAngle();
        if (hip !== 0) msg.hipAbductionDeg = hip;
        msg.skinning = skinning;
        if (handCollider !== "convex") msg.handCollider = handCollider;
        if (footCollider !== "convex") msg.footCollider = footCollider;
        if (handPose !== "open") msg.handPose = handPose;
        if (thumbPose !== undefined) msg.thumbPose = thumbPose;
        if (armPose !== undefined) msg.armPose = armPose;
        msg.maxSettleSteps = Number($("maxSettleSteps").value);
        const subdivision = drapeTimeSubdivision();
        if (subdivision !== undefined) msg.timeSubdivision = subdivision;
        const newtonStrategy = drapeNewtonStrategy();
        if (newtonStrategy !== undefined) msg.newtonStrategy = newtonStrategy;
        if (newtonStrategy?.kind === "nedo") {
          msg.nedoWeights = await readLocalNedoWeights();
          if (pending?.id !== id) return;
        }
        const integrator = drapeIntegrator();
        if (integrator !== undefined) msg.integrator = integrator;
        msg.twoStart = $("twoStart").checked;
        const schedule = drapeSchedule(msg.twoStart, msg.maxSettleSteps);
        if (schedule !== undefined) msg.schedule = schedule;
        const elasticHold = drapeElasticHoldSteps(schedule ? schedule.drape_steps : 36);
        if (elasticHold > 0) msg.elasticHoldSteps = elasticHold;
        const elasticEa = drapeElasticEa();
        if (elasticEa !== DEFAULT_ELASTIC_EA_N) msg.elasticEaN = elasticEa;
        const spacing = drapeSpacing();
        if (spacing !== DEFAULT_SPACING_MM) msg.spacingMm = spacing;
        const staticEq = drapeStaticEquilibrium();
        if (staticEq !== undefined) msg.staticEquilibrium = staticEq;
        const realism = readRealismControls("drape", 12);
        if (realism.self_stick_slip !== undefined && !$("selfContact").checked) {
          throw Error("Cloth-cloth self stick-slip friction requires self-contact to be enabled.");
        }
        if (realism.bending_model !== undefined) msg.bendingModel = realism.bending_model;
        if (realism.compression_model !== undefined) msg.compressionModel = realism.compression_model;
        if (realism.damping !== undefined) msg.damping = realism.damping;
        if (realism.adaptive_barrier !== undefined) msg.adaptiveBarrier = realism.adaptive_barrier;
        if (realism.stick_slip !== undefined) msg.stickSlip = realism.stick_slip;
        if (realism.self_stick_slip !== undefined) msg.selfStickSlip = realism.self_stick_slip;
        if (realism.mesh !== undefined) msg.mesh = realism.mesh;
        if (realism.construction !== undefined) msg.construction = realism.construction;
        if (realism.start_self_repulsion !== undefined) msg.startSelfRepulsion = realism.start_self_repulsion;
        msg.armDeg = drapeArmAngle();
        if (has("bodyFitFile")) {
          if (!$("bodyFitConsent").checked) throw Error("Associate the accepted fit with this wearer before draping.");
          msg.bodyFit = await read("bodyFitFile"); msg.bodyFitConsent = true;
        }
        msg.bytes = await read("body", true); msg.selfContactMm = $("selfContact").checked ? 2 : 0;
      }
      if (op === "exports") { const d = new Date(), pad = n => String(n).padStart(2, "0");
        msg.today = `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}`;
        msg.created = `${msg.today}T${pad(d.getHours())}:${pad(d.getMinutes())}`; }
      if (op === "cut" || op === "price") msg.options = rollOptionsMode() === "form" ? authoredRollOptions() : await read("cutOptions");
      if (op === "cut") {
        const marker = Number($("rollPreview").value || "1");
        if (!Number.isSafeInteger(marker) || marker < 1) throw Error("Preview marker number must be a positive integer.");
        msg.rollIndex = marker - 1;
      }
      if (["stock", "stockIdentities", "stockPrice"].includes(op)) msg.stockRequest = await read("stockRequest");
      if (op === "stockPrice") msg.stockPricing = await read("stockPricing");
      if (op === "cutJob") msg.cutJobRequest = await read("cutJobRequest");
      if (op === "price") { msg.quotes = await read("quotes"); msg.market = await read("market"); }
      if (op === "sew") {
        msg.options = await read("sewOptions"); msg.selectRecipes = $("sewOptimize").checked;
        if ($("sewPlanOnly").checked) msg.planOnly = true;
      }
      if (op === "sewPreview") {
        const cell = currentSewingPreviewCell(), operation = currentSewingPreviewOperation();
        if (!sewingPreviewSource || !cell || !operation) throw Error("Evaluate sewing, then choose a retained cell and operation before previewing.");
        msg.pattern = sewingPreviewSource.pattern; msg.options = sewingPreviewSource.options;
        msg.operation = operation.pass.id ?? operation.pass.seam;
        if (cell.cell !== null) msg.cell = cell.cell;
      }
    }
    if (outfit && (op === "bind" || boundOperations.includes(op) && !exchangeOps.includes(op))) msg.outfit = outfit;
    if (pending?.id !== id) return;
    if (op === "sew") pending.sewingInputs = { pattern: msg.pattern, options: msg.options };
    if (["exports", "fold"].includes(op)) pending.garmentInputs = {
      pattern: msg.pattern, fit: msg.fit, sourceSha: bound.pattern_sha256,
      ...(op === "fold" ? { model: new Blob([msg.bytes]), bodyFit: msg.bodyFit ?? null,
        ...(msg.nedoWeights ? { nedoWeights: new Blob([msg.nedoWeights]) } : {}),
        drapeSettings: { self_contact_mm: msg.selfContactMm, two_start: msg.twoStart,
          arm_abduction_deg: msg.armDeg, legs: msg.legs, leg_fraction: msg.legFraction, max_settle_steps: msg.maxSettleSteps,
          ...(msg.hipAbductionDeg !== undefined ? { hip_abduction_deg: msg.hipAbductionDeg } : {}),
          ...(msg.elasticHoldSteps !== undefined ? { elastic_hold_steps: msg.elasticHoldSteps } : {}),
          ...(msg.elasticEaN !== undefined ? { elastic_ea_n: msg.elasticEaN } : {}),
          ...(msg.spacingMm !== undefined ? { spacing_mm: msg.spacingMm } : {}),
          ...(msg.skinning !== "lbs" ? { skinning: msg.skinning } : {}),
          ...(msg.handCollider !== undefined ? { hand_collider: msg.handCollider } : {}),
          ...(msg.footCollider !== undefined ? { foot_collider: msg.footCollider } : {}),
          ...(msg.handPose !== undefined ? { hand_pose: msg.handPose } : {}),
          ...(msg.thumbPose !== undefined ? { thumb_pose: msg.thumbPose } : {}),
          ...(msg.armPose !== undefined ? { arm_pose: { ...msg.armPose } } : {}),
          ...(msg.timeSubdivision !== undefined ? { time_subdivision: msg.timeSubdivision } : {}),
          ...(msg.newtonStrategy !== undefined ? { newton_strategy: msg.newtonStrategy } : {}),
          ...(msg.integrator !== undefined ? { integrator: msg.integrator } : {}),
          ...(msg.schedule !== undefined ? msg.schedule : {}),
          ...(msg.staticEquilibrium !== undefined ? { static_equilibrium: msg.staticEquilibrium } : {}),
          ...(msg.bendingModel !== undefined ? { bending_model: msg.bendingModel } : {}),
          ...(msg.compressionModel !== undefined ? { compression_model: msg.compressionModel } : {}),
          ...(msg.damping !== undefined ? { damping: msg.damping } : {}),
          ...(msg.adaptiveBarrier !== undefined ? { adaptive_barrier: msg.adaptiveBarrier } : {}),
          ...(msg.stickSlip !== undefined ? { stick_slip: msg.stickSlip } : {}),
          ...(msg.selfStickSlip !== undefined ? { self_stick_slip: msg.selfStickSlip } : {}),
          ...(msg.mesh !== undefined ? { mesh: msg.mesh } : {}),
          ...(msg.construction !== undefined ? { construction: msg.construction } : {}),
          ...(msg.startSelfRepulsion !== undefined ? { start_self_repulsion: msg.startSelfRepulsion } : {}) } } : {}) };
    const transfer = [];
    if (msg.bytes) transfer.push(msg.bytes);
    if (msg.nedoWeights) transfer.push(msg.nedoWeights);
    worker.postMessage(msg, transfer);
  } catch (e) {
    if (pending?.id !== id) return;
    pending = null; error(String(e.message || e)); $("status").textContent = `${op} refused.`; controls();
    if (op === "pressure") $("pressureError").textContent = $("error").textContent;
  }
}
for (const el of commands) el.onclick = () => execute(el.dataset.command);
$("retryFold").onclick = () => {
  if (!ready || pending || $("retryFold").hidden || $("fold").disabled ||
      !$("selfContact").checked || $("drapeStartRepulsion").checked) return;
  const reason = $("foldCrossingReason").textContent;
  // Use the existing change handler to invalidate all dependent results before rereading the inputs.
  $("drapeStartRepulsion").click();
  return execute("fold", null, reason);
};
$("saveStudy").onclick = () => saveStudyInputs("study");
$("saveScenario").onclick = () => saveStudyInputs("scenario");
$("savedStudyFile").onchange = reopenStudy;
$("runSavedStudy").onclick = runSavedStudy;
$("clearSavedStudy").onclick = () => {
  if (pending?.savedReplay || pending?.op === "studyImport") start();
  if (savedStudy) clear([savedStudy.request.type]);
  forgetSavedStudy(); controls();
};
$("addScreenAttribute").onclick = addGuidedScreenAttribute;
$("clearScreenAttributes").onclick = () => {
  guidedScreenAttributes.length = 0; showGuidedScreenAttributes();
  if (guidedScreenMode()) invalidate(["screen"], true); else controls();
};
for (const id of ["screenMode", "guidedScreenQuery", "guidedScreenForm", "guidedScreenBasis", "guidedScreenEstimates", "guidedScreenMixed",
  "guidedScreenMechanics", "guidedScreenSteady", "guidedScreenThermal"]) {
  const changed = () => { if (id === "screenMode" || guidedScreenMode()) invalidate(["screen"], true); else controls(); };
  $(id).addEventListener("change", changed);
  if (id === "guidedScreenQuery") $(id).addEventListener("input", changed);
}
$("guidedScreenProperty").addEventListener("change", controls);
$("addStudyCandidate").onclick = () => {
  if (!source || !inspected || pending) return;
  try {
    if (studyCandidates.length >= 7) throw Error("Keep at most seven material choices plus the original baseline.");
    let key = $("studyCandidateName").value.trim();
    if (!key) {
      do { key = `material-${++studyCandidateSequence}`; } while (studyCandidates.some(candidate => candidate.key === key));
    }
    if (key === "baseline" || studyCandidates.some(candidate => candidate.key === key)) {
      throw Error("Choose a unique comparison name other than baseline.");
    }
    if (studyCandidates.some(candidate => candidate.selection === inspected)) {
      throw Error("This exact inspected selection is already in the shortlist.");
    }
    studyCandidates.push({ key, selection: inspected });
    $("studyCandidateName").value = ""; $("studyMode").value = "guided";
    showStudyCandidates(); invalidate(["study", "scenario"], true);
  } catch (e) { error(String(e.message || e)); }
};
$("addStudyConfiguration").onclick = () => {
  if (!source || pending) return;
  try {
    if (!interfaceReady) throw Error("Wait for the complete interface replacement, or clear unavailable evidence before saving.");
    if (defaultChange === null && !pieceChanges.size && interfaceChange === null && elasticChange === null) {
      throw Error("Assign a material, stage a finished band or supply an explicit interface replacement before saving a configuration.");
    }
    if (studyCandidates.length >= 7) throw Error("Keep at most seven alternatives plus the original baseline.");
    let key = $("studyConfigurationName").value.trim();
    if (!key) {
      do { key = `configuration-${++studyCandidateSequence}`; } while (studyCandidates.some(candidate => candidate.key === key));
    }
    if (key === "baseline" || new Blob([key]).size > 128 || studyCandidates.some(candidate => candidate.key === key)) {
      throw Error("Choose a unique configuration name of at most 128 UTF-8 bytes, other than baseline.");
    }
    const saved = changes();
    if (studyCandidates.some(candidate => candidate.changes === saved)) throw Error("This exact configuration is already in the shortlist.");
    studyCandidates.push({ key, changes: saved });
    $("studyConfigurationName").value = ""; $("studyMode").value = "guided";
    showStudyCandidates(); invalidate(["study", "scenario"], true);
  } catch (e) { error(String(e.message || e)); }
};
$("clearStudyCandidates").onclick = () => {
  studyCandidates.length = 0; showStudyCandidates();
  if (guidedStudyMode()) invalidate(["study", "scenario"], true); else controls();
};
$("studyMode").addEventListener("change", () => {
  ++guidedDesignAfterRead;
  invalidate(["study", "scenario", ...(pending?.op === "benchTrio" ? ["benchTrio"] : []),
    ...($("guidedScenarioPolicySource").value === "snapshot" ? ["scenarioDraft"] : [])], true);
});
function benchTrioChanged() {
  invalidate(["benchTrio", ...(benchTrioMode() ? ["study", "scenario"] : [])], true);
}
for (const id of [...Object.values(benchTrioFiles), "benchTrioTarget", "benchTrioPieces", "benchTrioInterfaces"]) {
  $(id).addEventListener("change", benchTrioChanged);
}
$("clearBenchTrioInterfaces").onclick = () => { $("benchTrioInterfaces").value = ""; benchTrioChanged(); };
$("guidedDesignRestartAdd").onclick = () => saveGuidedDesignRestart();
$("guidedDesignRestartClear").onclick = () => { guidedDesignRestarts.length = 0; changedGuidedDesignRestarts(); };
$("guidedDesignAfterAdd").onclick = () => saveGuidedDesignAfter();
$("guidedDesignAfterClear").onclick = () => { guidedDesignAfter.length = 0; changedGuidedDesignAfter(); };
for (const id of ["guidedDesignAfterKind", "guidedDesignAfterSeam", "guidedDesignAfterEnd", "guidedDesignAfterPiece",
  "guidedDesignAfterSeams", "guidedDesignAfterRatio"]) {
  const changed = () => { ++guidedDesignAfterRead; controls(); };
  $(id).addEventListener("change", changed);
  if (id === "guidedDesignAfterRatio") $(id).addEventListener("input", changed);
}
for (const id of ["guidedMaterialStrain", "guidedMaterialStrainScope", "guidedMaterialStrainInstances", "guidedMaterialStrainBudget"]) {
  $(id).addEventListener("change", changedGuidedScenarioDraft);
  if (!["guidedMaterialStrain", "guidedMaterialStrainScope"].includes(id)) $(id).addEventListener("input", changedGuidedScenarioDraft);
}
for (const id of ["guidedMaterialStrainRegionName", "guidedMaterialStrainRegionInstance", "guidedMaterialStrainRegionPolygon"]) {
  $(id).addEventListener("change", changedGuidedScenarioDraft);
  $(id).addEventListener("input", changedGuidedScenarioDraft);
}
$("saveMaterialStrainRegion").onclick = saveGuidedMaterialStrainRegion;
$("clearMaterialStrainRegions").onclick = () => {
  guidedMaterialStrainRegions.clear(); showGuidedMaterialStrainRegions(); changedGuidedScenarioDraft();
};
for (const id of ["guidedContactRegionName", "guidedContactRegionInstance", "guidedContactRegionPolygon"]) {
  const changed = () => {
    if ($("guidedContactLoads").checked && $("guidedContactLoadsScope").value === "regions") changedGuidedScenarioDraft();
    else controls();
  };
  $(id).addEventListener("change", changed); $(id).addEventListener("input", changed);
}
$("saveContactRegion").onclick = saveGuidedContactRegion;
$("clearContactRegions").onclick = () => {
  if (!$("guidedContactLoads").checked || $("guidedContactLoadsScope").value !== "regions") return;
  guidedContactRegions.clear(); showGuidedContactRegions(); changedGuidedScenarioDraft();
};
$("saveRegionalObjective").onclick = saveGuidedRegionalObjective;
$("clearRegionalObjectives").onclick = () => {
  if (!source || !guidedStudyMode()) return;
  guidedRegionalObjectives.clear(); showGuidedRegionalObjectives(); changedGuidedRegionalObjectives();
};
for (const id of ["guidedRegionalObjectiveMetric", "guidedRegionalObjectiveName", "guidedRegionalObjectiveDirection"]) {
  $(id).addEventListener("change", changedGuidedRegionalObjectives);
  if (id === "guidedRegionalObjectiveName") $(id).addEventListener("input", changedGuidedRegionalObjectives);
}
$("saveRegionalConstraint").onclick = saveGuidedRegionalConstraint;
$("clearRegionalConstraints").onclick = () => {
  if (!source || !guidedStudyMode()) return;
  guidedRegionalConstraints.clear(); showGuidedRegionalConstraints(); changedGuidedRegionalConstraints();
};
for (const id of ["guidedRegionalMetric", "guidedRegionalName", "guidedRegionalMinimum", "guidedRegionalMaximum"]) {
  $(id).addEventListener("change", changedGuidedRegionalConstraints);
  if (id !== "guidedRegionalMetric") $(id).addEventListener("input", changedGuidedRegionalConstraints);
}
for (const id of ["guidedContactLoads", "guidedContactLoadsScope", "guidedContactLoadsInstances", "guidedContactVertexBudget", "guidedContactPairBudget"]) {
  const changed = () => {
    if (id === "guidedContactLoads" || $("guidedContactLoads").checked) changedGuidedScenarioDraft();
    else controls();
  };
  $(id).addEventListener("change", changed);
  if (!["guidedContactLoads", "guidedContactLoadsScope"].includes(id)) $(id).addEventListener("input", changed);
}
for (const [, id, file] of guidedTransportSources) {
  $(id).addEventListener("change", changedGuidedScenarioDraft);
  $(file).addEventListener("change", () => {
    if ($(id).checked && (id !== "guidedVaporSurface" || guidedVaporSurfaceMode() === "file") &&
      (id !== "guidedCoverage" || guidedCoverageMode() === "file")) changedGuidedScenarioDraft();
    else controls();
  });
}
$("guidedCoverageSource").addEventListener("change", () => {
  if ($("guidedCoverage").checked) changedGuidedScenarioDraft(); else controls();
});
for (const id of guidedCoverageFields) {
  const changed = () => {
    if ($(id).disabled) { controls(); return; }
    const used = guidedCoverageTopologyFields.includes(id) ? guidedCoverageTopologyActive() :
      $("guidedCoverage").checked && guidedCoverageMode() === "form";
    if (used) changedGuidedScenarioDraft(); else controls();
  };
  $(id).addEventListener("change", changed); $(id).addEventListener("input", changed);
}
$("saveCoverageLayer").onclick = () => saveGuidedCoverageTopology(false);
$("saveCoverageInterface").onclick = () => saveGuidedCoverageTopology(true);
$("clearCoverageTopology").onclick = () => {
  if (!source || !guidedScenarioMode() || !guidedCoverageTopologyActive()) return;
  guidedCoverageLayers.clear(); guidedCoverageInterfaces.clear(); showGuidedCoverageTopology(); changedGuidedScenarioDraft();
};
$("guidedVaporSurfaceSource").addEventListener("change", () => {
  if ($("guidedVaporSurface").checked) changedGuidedScenarioDraft(); else controls();
});
for (const [id, form] of Object.entries(sheetConditionForms)) {
  $(id + "Source").addEventListener("change", () => invalidate([form.operation, ...guidedSourceStudies(id)], true));
  for (const [field] of form.fields) {
    const changed = () => {
      if ($(field).disabled) { controls(); return; }
      if (sheetConditionsMode(id) === "form") invalidate([form.operation, ...guidedSourceStudies(id)], true);
      else controls();
    };
    $(field).addEventListener("change", changed); $(field).addEventListener("input", changed);
  }
}
for (const prefix of ["heatExterior", "guidedCoverageExterior"]) {
  for (const suffix of exteriorSuffixes) {
    const changed = () => {
      if ($(prefix + suffix).disabled) { controls(); return; }
      if (prefix === "heatExterior" && sheetConditionsMode("heatConditions") === "form") {
        invalidate(["heat", ...guidedSourceStudies("heatConditions")], true);
      } else if (prefix === "guidedCoverageExterior" && guidedScenarioMode() && $("guidedCoverage").checked && guidedCoverageMode() === "form") {
        changedGuidedScenarioDraft();
      } else controls();
    };
    $(prefix + suffix).addEventListener("change", changed);
    $(prefix + suffix).addEventListener("input", changed);
  }
}
for (const suffix of filmSuffixes) {
  const changed = () => {
    if ($("guidedCoverageBare" + suffix).disabled) { controls(); return; }
    changedGuidedScenarioDraft();
  };
  $("guidedCoverageBare" + suffix).addEventListener("change", changed);
  $("guidedCoverageBare" + suffix).addEventListener("input", changed);
}
$("guidedMotionSource").addEventListener("change", () => {
  if ($("guidedScenarioMotion").checked) changedGuidedScenarioDraft(); else controls();
});
$("guidedMotionFile").addEventListener("change", () => {
  if (guidedMotionMode() === "file") changedGuidedScenarioDraft(); else controls();
});
for (const id of ["guidedMotionCompression", "guidedMotionCompressionFile", "guidedMotionCompressionTarget"]) {
  $(id).addEventListener("change", () => {
    if (guidedMotionMode() === "form" && ($("guidedMotionHeat").checked || $("guidedMotionCoverage").checked) &&
        (id === "guidedMotionCompression" || $("guidedMotionCompression").checked)) changedGuidedScenarioDraft();
    else controls();
  });
}
for (const [id, active] of [
  ["guidedMotionWaterMode", () => true],
  ...guidedMotionLiquidSources.map(([mode, , file]) => [file, () => $("guidedMotionWaterMode").value === mode]),
  ["guidedMotionWaterMechanical", () => $("guidedMotionWaterMode").value === "direct"],
  ["guidedMotionWaterMechanicsFile", () => $("guidedMotionWaterMode").value === "direct" && $("guidedMotionWaterMechanical").checked],
  ["guidedMotionWaterSupply", () => $("guidedMotionWaterMode").value === "direct"],
  ["guidedMotionWaterSupplyFile", () => $("guidedMotionWaterMode").value === "direct" && $("guidedMotionWaterSupply").checked],
  ["guidedMotionWaterDonor", () => $("guidedMotionWaterMode").value === "direct"],
  ["guidedMotionWaterDonorFile", () => $("guidedMotionWaterMode").value === "direct" && $("guidedMotionWaterDonor").checked],
  ["guidedMotionWaterAmbientMode", () => $("guidedMotionWaterMode").value === "direct"],
  ["guidedMotionWaterAmbientFile", () => $("guidedMotionWaterMode").value === "direct" && ($("guidedMotionWaterAmbientMode").value || "none") === "constant"],
]) $(id).addEventListener("change", () => {
  ++waterAmbientBindRead;
  if (guidedMotionMode() === "form" && $("guidedMotionHeat").checked && active()) changedGuidedScenarioDraft();
  else controls();
});
for (const id of ["guidedMotionWaterAmbientInterval", "guidedMotionWaterAmbientIntervalFile"]) {
  $(id).addEventListener("change", () => { ++waterAmbientBindRead; controls(); });
}
$("saveMotionWaterAmbientInterval").onclick = () => saveGuidedMotionWaterAmbientInterval();
$("clearMotionWaterAmbientIntervals").onclick = () => {
  ++waterAmbientBindRead;
  if (!guidedMotionWaterAmbientIntervals.size) return;
  guidedMotionWaterAmbientIntervals.clear();
  syncGuidedMotionWaterAmbientIntervals();
  if (guidedMotionMode() === "form" && $("guidedMotionHeat").checked &&
      ($("guidedMotionWaterMode").value || "none") === "direct" &&
      ($("guidedMotionWaterAmbientMode").value || "none") === "intervals") changedGuidedScenarioDraft();
  else controls();
};
$("addMotionKeyframe").onclick = () => saveGuidedMotionKeyframe();
$("clearMotionKeyframes").onclick = () => {
  if (guidedMotionMode() !== "form") return;
  guidedMotionKeyframes.length = 0; changedGuidedMotionDraft();
};
for (const [domain, initials] of [["Heat", guidedMotionHeatInitials], ["Coverage", guidedMotionCoverageInitials]]) {
  $(`addMotion${domain}Instance`).onclick = () => saveGuidedMotionHeatInitial(domain);
  $(`clearMotion${domain}Instances`).onclick = () => {
    if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$("guidedMotion" + domain).checked
      || domain === "Heat" && $("guidedMotionHeatInitialMode").value === "profiles") return;
    initials.clear(); showGuidedMotionHeatInitials(domain); changedGuidedMotionDraft();
  };
}
$("guidedMotionHeatInitialMode").addEventListener("change", () => {
  if (guidedMotionMode() === "form" && $("guidedMotionHeat").checked) changedGuidedMotionDraft(); else controls();
});
$("addMotionHeatProfile").onclick = saveGuidedMotionHeatProfile;
$("clearMotionHeatProfiles").onclick = () => {
  if (!source || !guidedScenarioMode() || guidedMotionMode() !== "form" || !$("guidedMotionHeat").checked
    || $("guidedMotionHeatInitialMode").value !== "profiles") return;
  guidedMotionHeatProfiles.clear(); showGuidedMotionHeatProfiles(); changedGuidedMotionDraft();
};
$("guidedScenarioMotion").addEventListener("change", changedGuidedMotionDraft);
$("guidedMotionWind").addEventListener("change", () => {
  if (guidedMotionMode() === "form") changedGuidedMotionDraft(); else controls();
});
for (const domain of ["Heat", "Coverage"]) {
  const prefix = "guidedMotion" + domain;
  for (const suffix of ["", "Initial", "Step", "Budget", ...(domain === "Heat" ? ["Cells"] : ["GeometryBudget"]),
    ...guidedMotionHeating.map(([suffix]) => suffix)]) {
    const changed = () => {
      if (guidedMotionMode() === "form" && (!suffix || $(prefix).checked)
        && !(domain === "Heat" && suffix === "Initial" && $("guidedMotionHeatInitialMode").value === "profiles")) changedGuidedMotionDraft();
      else controls();
    };
    $(prefix + suffix).addEventListener("change", changed);
    if (suffix && !guidedMotionHeating.some(([id]) => id === suffix)) $(prefix + suffix).addEventListener("input", changed);
  }
}
for (const id of ["guidedMotionStep", "guidedMotionTurn", "guidedMotionTrials", "guidedMotionPairs", "guidedMotionVertices", "guidedScenarioMotionTrials"]) {
  const changed = () => {
    if (guidedMotionMode() === "form" || (guidedMotionMode() === "file" && id === "guidedScenarioMotionTrials")) changedGuidedMotionDraft();
    else controls();
  };
  $(id).addEventListener("change", changed); $(id).addEventListener("input", changed);
}
for (const id of ["guidedMotionCarry", "guidedMotionCarryRadiusMm"]) {
  const changed = () => {
    if (guidedMotionMode() === "form" && (id === "guidedMotionCarry" || $("guidedMotionCarry").checked)) changedGuidedMotionDraft();
    else controls();
  };
  $(id).addEventListener("change", changed);
  if (id !== "guidedMotionCarry") $(id).addEventListener("input", changed);
}
for (const id of ["guidedMotionPoseSampling", "guidedMotionPoseStep", "guidedMotionPoseSegments"]) {
  const changed = () => {
    if (guidedMotionMode() === "form" && (id === "guidedMotionPoseSampling" || $("guidedMotionPoseSampling").checked)) changedGuidedMotionDraft();
    else controls();
  };
  $(id).addEventListener("change", changed);
  if (id !== "guidedMotionPoseSampling") $(id).addEventListener("input", changed);
}
for (const id of ["guidedMotionTime", "guidedMotionArm", "guidedMotionLegs", "guidedMotionLegFraction",
  ...legJointFields.map(([suffix]) => "guidedMotionLeg" + suffix),
  "guidedMotionIndependentArms", "guidedMotionArmLeft", "guidedMotionArmRight",
  "guidedMotionElbows", "guidedMotionElbowLeft", "guidedMotionElbowRight",
  "guidedMotionTranslate", "guidedMotionRootX", "guidedMotionRootY", "guidedMotionRootZ",
  "guidedMotionRotate", "guidedMotionRotationX", "guidedMotionRotationY", "guidedMotionRotationZ",
  "guidedMotionWindX", "guidedMotionWindY", "guidedMotionWindZ",
  "guidedMotionHeatInside", "guidedMotionHeatOutside", "guidedMotionHeatInsideFilm", "guidedMotionHeatOutsideFilm",
  "guidedMotionHeatInstance", "guidedMotionHeatInstanceInitial", "guidedMotionCoverageInstance", "guidedMotionCoverageInstanceInitial",
  "guidedMotionHeatProfileInstance", "guidedMotionHeatProfileValues",
  ...["guidedMotionCoverage", "guidedMotionExposed", "guidedMotionCoverageBare"].flatMap(prefix => filmSuffixes.map(suffix => prefix + suffix)),
  ...motionExteriorPrefixes.flatMap(prefix => exteriorSuffixes.map(suffix => prefix + suffix)),
  "guidedMotionExposedMode"]) {
  $(id).addEventListener("change", controls);
  if (!["guidedMotionLegs", "guidedMotionExposedMode", "guidedMotionIndependentArms", "guidedMotionElbows", "guidedMotionTranslate", "guidedMotionRotate"].includes(id)) $(id).addEventListener("input", controls);
}
for (const id of ["scenarioMode", "guidedScenarioFitSource", "guidedScenarioHeat", "guidedScenarioSelfContact",
  "guidedScenarioSpacing", "guidedScenarioSewSteps", "guidedScenarioDrapeSteps", "guidedScenarioStep",
  "guidedScenarioSettle", "guidedScenarioElasticHold", "guidedScenarioMeshBudget", "guidedScenarioFrameBudget"]) {
  const changed = () => {
    if (id === "scenarioMode") refreshGuidedDesignCases();
    invalidate(id === "scenarioMode" ? ["scenario", "scenarioDraft"] : [guidedMatrixMode() ? "scenarioDraft" : "scenario"], true);
  };
  $(id).addEventListener("change", changed);
  if (!["scenarioMode", "guidedScenarioFitSource", "guidedScenarioHeat", "guidedScenarioSelfContact"].includes(id)) $(id).addEventListener("input", changed);
}
for (const id of ["guidedScenarioSubdivision", "guidedScenarioSubdivisionHalvings", "guidedScenarioSubdivisionTrials"]) {
  const changed = () => {
    if (id === "guidedScenarioSubdivision" || $("guidedScenarioSubdivision").checked) changedGuidedScenarioDraft();
    else controls();
  };
  $(id).addEventListener("change", changed);
  if (id !== "guidedScenarioSubdivision") $(id).addEventListener("input", changed);
}
for (const id of ["guidedScenarioNewtonStrategy", "guidedScenarioNedoIterations", "guidedScenarioIntegrator", "guidedScenarioRhoInf"]) {
  const changed = () => {
    if (id === "guidedScenarioRhoInf" && $("guidedScenarioIntegrator").value !== "generalized_alpha") controls();
    else if (id === "guidedScenarioNedoIterations" && !["nedo", "nedo_fixed"].includes($("guidedScenarioNewtonStrategy").value)) controls();
    else changedGuidedScenarioDraft();
  };
  $(id).addEventListener("change", changed);
  if (id !== "guidedScenarioNewtonStrategy" && id !== "guidedScenarioIntegrator") $(id).addEventListener("input", changed);
}
for (const id of ["guidedScenarioStaticEquilibrium", "guidedScenarioStaticTolMm", "guidedScenarioStaticMaxNewton"]) {
  const changed = () => {
    if (id === "guidedScenarioStaticEquilibrium" || $("guidedScenarioStaticEquilibrium").checked) changedGuidedScenarioDraft();
    else controls();
  };
  $(id).addEventListener("change", changed);
  if (id !== "guidedScenarioStaticEquilibrium") $(id).addEventListener("input", changed);
}
for (const suffix of REALISM_SUFFIXES) {
  const id = "guidedScenario" + suffix;
  const changed = () => changedGuidedScenarioDraft();
  $(id).addEventListener("change", changed);
  if (REALISM_NUM_SUFFIXES.includes(suffix)) $(id).addEventListener("input", changed);
}
$("addScenarioCase").onclick = () => freezeGuidedScenarioCase();
$("clearScenarioCases").onclick = () => { guidedScenarioDrafts.length = 0; changedGuidedScenarioDrafts(); };
for (const id of ["guidedScenarioCaseName", "guidedScenarioPolicySource", "guidedScenarioComparison", "guidedScenarioMatrixBudget"]) {
  const changed = () => invalidate(id === "guidedScenarioMatrixBudget" ? ["scenario", "scenarioDraft"] : ["scenarioDraft"], true);
  $(id).addEventListener("change", changed);
  if (["guidedScenarioCaseName", "guidedScenarioMatrixBudget"].includes(id)) $(id).addEventListener("input", changed);
}
$("clearGuidedInventory").onclick = () => {
  $("guidedInventory").value = ""; roundFiles.delete("guidedInventory");
  if (guidedStudyMode()) invalidate(["study", "scenario"], true); else controls();
};
$("clearStockRequest").onclick = () => selectStockRequest(null);
for (const id of ["studyTarget", "studyPieces", "guidedStockMode", "guidedCutting", "guidedCuttingSource", "guidedMass", "guidedInventoryComplete", "guidedInventory",
  "guidedDesign", "guidedDesignPieces", "guidedDesignVertices", "guidedDesignCurveControls", ...Object.values(guidedDesignFields), "guidedDesignMax", "guidedDesignGridBudget",
  "guidedDesignMode", "guidedDesignJoint", "guidedDesignInterpolate", "guidedDesignConstraintInterpolate", "guidedDesignObjective", "guidedDesignRestore", "guidedDesignMaterial", "guidedDesignMultiple", "guidedDesignMaterials", "guidedDesignCase", "guidedDesignEvaluations", "guidedDesignDomainRestarts",
  "guidedSewing", "guidedPurchasing", "guidedCombinedCost", "guidedBasis", "guidedStudyMixed", "guidedLimitBasis", "guidedHeatDirection", "guidedHeatMinimumLimit",
  "guidedCopies", "guidedGap", "guidedEdge", "guidedEnd", "guidedAllowance",
  ...[...guidedMetrics, ...guidedDirectionalMetrics].flatMap(([prefix]) => [`${prefix}Goal`, `${prefix}Limit`]),
  ...guidedTransportMetrics.flatMap(([prefix]) => [`${prefix}Goal`, `${prefix}Direction`, `${prefix}MinimumLimit`, `${prefix}Limit`]),
  ...guidedRequired.map(([id]) => id)]) {
  const changed = () => {
    if (["guidedDesign", "guidedDesignMode"].includes(id)) ++guidedDesignAfterRead;
    if (["studyTarget", "studyPieces"].includes(id) && !studyNeedsTarget()) { controls(); return; }
    if (id === "guidedDesignMaterial") {
      const key = $(id).value, original = guidedDesignMaterialSource(key);
      guidedDesignNomination = key && original !== null ? { key, source: original, invalidated: false } : null;
      refreshGuidedDesignMaterials();
    }
    if (id === "guidedDesignMaterials") {
      const keys = Array.from($(id).selectedOptions, option => option.value);
      guidedDesignNominations.clear();
      for (const key of keys) {
        const original = guidedDesignMaterialSource(key);
        if (original !== null) guidedDesignNominations.set(key, { source: original, invalidated: false });
      }
      refreshGuidedDesignMaterials();
    }
    if (id === "guidedDesignCase") {
      const key = $(id).value, cases = currentGuidedScenarioCases();
      guidedDesignCaseNomination = key && cases?.original === scenarioSourceIdentity() && cases.keys.includes(key) ?
        { key, source: cases.original, invalidated: false } : null;
      refreshGuidedDesignCases();
    }
    if (Object.values(guidedDesignFields).includes(id) || ["guidedDesignPieces", "guidedDesignVertices", "guidedDesignCurveControls"].includes(id)) {
      if (guidedDesignVariables.length) guidedDesignVariables[guidedDesignCurrent] = captureGuidedDesignVariable();
      showGuidedDesignVariables();
    }
    if (id === "guidedCutting" && !$(id).checked) {
      for (const [prefix, , scope] of guidedMetrics) if (scope === guidedStockMode() && prefix !== "guidedOrderCost") $(`${prefix}Goal`).checked = false;
    }
    if (id === "guidedCuttingSource" && $(id).value !== "file") $("guidedCutTimeGoal").checked = false;
    if (id === "guidedMass" && !$(id).checked) $("guidedMassGoal").checked = false;
    if (id === "guidedSewing" && !$(id).checked) {
      for (const goal of ["guidedSewTimeGoal", "guidedMakespanGoal", "guidedScheduledFeedGoal", "guidedMaxTardinessGoal", "guidedThreadLengthGoal", "guidedThreadCostGoal"]) $(goal).checked = false;
    }
    if (id === "guidedPurchasing" && !$(id).checked) $("guidedOrderCostGoal").checked = false;
    if (id === "guidedCombinedCost" && !$(id).checked) $("guidedCombinedCostGoal").checked = false;
    if (guidedStudyMode()) invalidate(["study", "scenario",
      ...($("guidedScenarioPolicySource").value === "snapshot" ? ["scenarioDraft"] : [])], true); else controls();
  };
  $(id).addEventListener("change", changed);
  if (id.endsWith("Limit") || ["guidedCopies", "guidedGap", "guidedEdge", "guidedEnd", "guidedAllowance",
    "guidedDesignKey", "guidedDesignAt", "guidedDesignMultiplier", "guidedDesignValues", "guidedDesignDx", "guidedDesignDy",
    "guidedDesignMax", "guidedDesignGridBudget", "guidedDesignLower", "guidedDesignUpper", "guidedDesignInitial",
    "guidedDesignInitialStep", "guidedDesignMinimumStep", "guidedDesignEvaluations", "guidedDesignDomainRestarts"].includes(id)) $(id).addEventListener("input", changed);
}
$("rollPreview").addEventListener("change", () => invalidate(["cut"]));
$("sewPlanOnly").addEventListener("change", () => invalidate(["sew"], true));
$("sewPrint").onclick = () => {
  if ($("sewPrint").disabled || !currentSewingPreviewOperation()) return;
  document.body.classList.add("print-sewing");
  window.addEventListener("afterprint", () => document.body.classList.remove("print-sewing"), { once: true });
  window.print();
};
$("sewPreviewCell").addEventListener("change", () => {
  invalidate(["sewPreview"], true); refreshSewingPreviewOperations(); controls();
});
$("sewPreviewOperation").addEventListener("change", () => {
  invalidate(["sewPreview"], true); describeSewingPreviewSelection(); controls();
});
$("cancel").onclick = () => { cancelPhotoReturn(); if (patternTransfer) patternTransfer.payload = null;
  clear(["sewPreview"]); start(); $("status").textContent = "Cancelled; reloading local engine."; };
$("loadedInsulation").onclick = () => {
  $("query").value = "rogale";
  return execute("catalog");
};
$("catalog").onchange = () => {
  if (!$("catalog").value) return;
  invalidateThermalSelection();
  resetOriginSource();
  ++selectionRead;
  if (selectionOperations.includes(pending?.op) || pending?.op === "stageElastic") start();
  $("selection").value = text({ id: $("catalog").value, allow_estimates: false });
  preparedBy = null; inspected = null; $("detail").textContent = ""; $("capabilities").replaceChildren(); controls();
};
$("selection").addEventListener("input", () => {
  invalidateThermalSelection();
  resetOriginSource();
  ++selectionRead;
  preparedBy = null; inspected = null; $("detail").textContent = ""; $("capabilities").replaceChildren();
  if (selectionOperations.includes(pending?.op) || pending?.op === "stageElastic") start(); controls();
});
$("selectionFile").onchange = async () => {
  invalidateThermalSelection();
  resetOriginSource();
  const rev = ++selectionRead; preparedBy = null; inspected = null; $("detail").textContent = ""; $("capabilities").replaceChildren();
  if (selectionOperations.includes(pending?.op) || pending?.op === "stageElastic") start(); controls();
  try { const data = await read("selectionFile"); if (rev !== selectionRead) return;
    invalidateThermalSelection(); $("selection").value = data; controls(); }
  catch (e) { if (rev === selectionRead) error(String(e.message || e)); }
};
function parsePattern(raw) {
  const data = JSON.parse(raw);
  if (!Array.isArray(data?.pieces) || data.pieces.length > 4096) throw Error("Pattern needs at most 4096 source pieces.");
  return data;
}
function guidedDesignSeamIds() {
  return (Array.isArray(source?.seams) ? source.seams : []).map(seam => seam?.id).filter(id => typeof id === "string");
}
function ensureGuidedDesignAfterSources() {
  if (!source || guidedDesignAfterSource === source) return;
  guidedDesignAfterSource = source; guidedDesignAfterProblem = "";
  for (const id of ["guidedDesignAfterSeam", "guidedDesignAfterPiece", "guidedDesignAfterSeams"]) $(id).replaceChildren();
  const option = (id, value, label) => {
    const node = document.createElement("option"); node.value = value; node.textContent = label; $(id).append(node);
  };
  option("guidedDesignAfterSeam", "", "Choose an original seam");
  option("guidedDesignAfterPiece", "", "Choose an original piece");
  const seams = guidedDesignSeamIds().filter(id => id.trim());
  if (seams.length > 2048) {
    guidedDesignAfterProblem = "The guided seam selector supports up to 2048 named source seams. Use a complete design request for this larger source; linked alterations without these adjustments remain available.";
  } else {
    for (const id of seams) {
      option("guidedDesignAfterSeam", id, id); option("guidedDesignAfterSeams", id, id);
    }
    for (const piece of source.pieces) option("guidedDesignAfterPiece", piece.id, piece.id);
  }
  $("guidedDesignAfterSourceStatus").textContent = guidedDesignAfterProblem ||
    (!seams.length ? "The original pattern has no named seams to select. Other linked alterations remain available." : "");
  $("guidedDesignAfterSourceStatus").hidden = !$("guidedDesignAfterSourceStatus").textContent;
  $("guidedDesignAfterSeam").value = ""; $("guidedDesignAfterPiece").value = "";
}
function showGuidedDesignAfter() {
  const parent = $("guidedDesignAfterList"); parent.replaceChildren(); guidedDesignAfterButtons.length = 0;
  for (const [index, operation] of guidedDesignAfter.entries()) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${index + 1}: ` + (operation.op === "true_seam" ?
      `true ${operation.seam}, B-side ${operation.end}.` :
      operation.op === "treatment" ? (() => {
        const request = JSON.parse(operation.request);
        return `${request.mode === "treat" ? "apply qualified treatment" : "compensate cutting geometry"} on ${Object.keys(request.pieces).join(", ")}. Original request saved.`;
      })() :
      `cap ease on ${operation.piece}, seams ${operation.seams.join(", ")}, total ratio ${operation.target_ratio}.`);
    row.append(label);
    const action = (title, handler, unavailable = false) => {
      const button = document.createElement("button"); button.type = "button"; button.textContent = title; button.onclick = handler;
      guidedDesignAfterButtons.push({ button, unavailable }); row.append(button);
    };
    action(`Replace adjustment ${index + 1} from current controls`, () => saveGuidedDesignAfter(operation));
    action(`Move adjustment ${index + 1} earlier`, () => {
      const i = guidedDesignAfter.indexOf(operation); if (i <= 0) return;
      [guidedDesignAfter[i - 1], guidedDesignAfter[i]] = [guidedDesignAfter[i], guidedDesignAfter[i - 1]];
      changedGuidedDesignAfter();
    }, index === 0);
    action(`Move adjustment ${index + 1} later`, () => {
      const i = guidedDesignAfter.indexOf(operation); if (i < 0 || i + 1 >= guidedDesignAfter.length) return;
      [guidedDesignAfter[i], guidedDesignAfter[i + 1]] = [guidedDesignAfter[i + 1], guidedDesignAfter[i]];
      changedGuidedDesignAfter();
    }, index + 1 === guidedDesignAfter.length);
    action(`Remove adjustment ${index + 1}`, () => {
      const i = guidedDesignAfter.indexOf(operation); if (i < 0) return;
      guidedDesignAfter.splice(i, 1); changedGuidedDesignAfter();
    });
    parent.append(row);
  }
  $("guidedDesignAfterSummary").textContent = guidedDesignAfter.length ?
    `${guidedDesignAfter.length} ordered seam/treatment steps. These share the 16-operation limit with every linked site.` :
    "No seam adjustments or treatment steps added. Linked alterations retain the original seam checks.";
}
function changedGuidedDesignAfter() {
  ++guidedDesignAfterRead;
  showGuidedDesignAfter();
  if (guidedStudyMode() && $("guidedDesign").checked) invalidate(["study", "scenario"], true);
  else controls();
}
async function saveGuidedDesignAfter(replacing = null) {
  if (!source || !guidedStudyMode() || !$("guidedDesign").checked) return;
  const revision = ++guidedDesignAfterRead, originalSource = source, generation = epoch;
  const current = () => revision === guidedDesignAfterRead && originalSource === source && generation === epoch &&
    guidedStudyMode() && $("guidedDesign").checked;
  try {
    ensureGuidedDesignAfterSources();
    const kind = $("guidedDesignAfterKind").value;
    if (guidedDesignAfterProblem && kind !== "treatment") throw Error(guidedDesignAfterProblem);
    let operation;
    if (kind === "true_seam") operation = { op: kind, seam: $("guidedDesignAfterSeam").value, end: $("guidedDesignAfterEnd").value };
    else if (kind === "cap_ease") {
      const ratio = $("guidedDesignAfterRatio").value.trim();
      if (!ratio) throw Error("Declare a positive target total cap / armhole length ratio.");
      operation = { op: kind, piece: $("guidedDesignAfterPiece").value,
        seams: Array.from($("guidedDesignAfterSeams").selectedOptions, option => option.value), target_ratio: Number(ratio) };
    } else if (kind === "treatment") {
      const file = $("treatmentRequest").files[0];
      if (!file) throw Error("Choose a qualified piece-treatment request under Laundering and dimensional treatment first.");
      if (file.size > 256 * 1024) throw Error("Guided treatment request exceeds 256 KiB; no source was read.");
      const data = await file.arrayBuffer();
      if (!current()) return;
      if (data.byteLength > 256 * 1024) throw Error("Guided treatment request exceeds 256 KiB.");
      operation = { op: kind, request: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(data) };
    } else throw Error("Choose seam truing, cap ease or a qualified treatment.");
    const operations = guidedDesignAfter.slice(), index = replacing ? operations.indexOf(replacing) : -1;
    if (replacing && index < 0) throw Error("Choose a current adjustment to replace.");
    if (replacing) operations[index] = operation; else operations.push(operation);
    const retained = buildGuidedDesignAfterOperations(operations, source.pieces.map(piece => piece.id), guidedDesignSeamIds());
    guidedDesignAfter.splice(0, guidedDesignAfter.length, ...retained); changedGuidedDesignAfter();
  } catch (e) { if (current()) error(String(e.message || e)); }
}
function refreshGuidedDesignRestartInputs() {
  const names = guidedDesignVariables.map(variable => variable.key);
  if (JSON.stringify(names) === JSON.stringify(guidedDesignRestartNames)) return;
  const draft = new Map(guidedDesignRestartInputs.map(({ key, input }) => [key, input.value]));
  guidedDesignRestartNames = names; guidedDesignRestartInputs.length = 0;
  const parent = $("guidedDesignRestartFields"); parent.replaceChildren();
  for (const key of names) {
    const label = document.createElement("label"), input = document.createElement("input");
    label.textContent = `${key || "Unnamed variable"} (mm) `;
    input.type = "number"; input.step = "any"; input.value = draft.get(key) ?? "";
    input.ariaLabel = `Additional start: ${key || "unnamed variable"} (mm)`;
    input.addEventListener("input", controls); input.addEventListener("change", controls);
    label.append(input); parent.append(label); guidedDesignRestartInputs.push({ key, input });
  }
}
function showGuidedDesignRestarts() {
  const parent = $("guidedDesignRestartList"); parent.replaceChildren(); guidedDesignRestartButtons.length = 0;
  for (const [index, point] of guidedDesignRestarts.entries()) {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `Additional start ${index + 1}: ` + Object.entries(point).map(([key, value]) => `${key} = ${value} mm`).join("; ");
    row.append(label);
    const action = (title, handler, unavailable = false) => {
      const button = document.createElement("button"); button.type = "button"; button.textContent = title; button.onclick = handler;
      guidedDesignRestartButtons.push({ button, unavailable }); row.append(button);
    };
    action(`Edit additional start ${index + 1}`, () => {
      for (const { key, input } of guidedDesignRestartInputs) input.value = Object.hasOwn(point, key) ? String(point[key]) : "";
      controls();
    });
    action(`Replace additional start ${index + 1} from current controls`, () => saveGuidedDesignRestart(point));
    action(`Move additional start ${index + 1} earlier`, () => {
      const i = guidedDesignRestarts.indexOf(point); if (i <= 0) return;
      [guidedDesignRestarts[i - 1], guidedDesignRestarts[i]] = [guidedDesignRestarts[i], guidedDesignRestarts[i - 1]];
      changedGuidedDesignRestarts();
    }, index === 0);
    action(`Remove additional start ${index + 1}`, () => {
      const i = guidedDesignRestarts.indexOf(point); if (i < 0) return;
      guidedDesignRestarts.splice(i, 1); changedGuidedDesignRestarts();
    });
    parent.append(row);
  }
  $("guidedDesignRestartSummary").textContent = guidedDesignRestarts.length ?
    `${guidedDesignRestarts.length} additional starting points, in the displayed order. All share the unique-trial allowance.` :
    "No additional starts. Discovery begins at the variables' initial values.";
}
function changedGuidedDesignRestarts() {
  showGuidedDesignRestarts();
  if (guidedStudyMode() && $("guidedDesign").checked && $("guidedDesignMode").value === "adaptive") {
    invalidate(["study", "scenario", ...($("guidedScenarioPolicySource").value === "snapshot" ? ["scenarioDraft"] : [])], true);
  } else controls();
}
function saveGuidedDesignRestart(replacing = null) {
  if (!source || !guidedStudyMode() || !$("guidedDesign").checked || $("guidedDesignMode").value !== "adaptive") return;
  try {
    const variables = guidedDesignVariableInputs("adaptive");
    const point = Object.fromEntries(guidedDesignRestartInputs.map(({ key, input }) => {
      if (!input.value.trim()) throw Error(`Supply an additional starting value for ${key}.`);
      return [key, Number(input.value)];
    }));
    const [validated] = buildGuidedDesignRestartPoints([point], variables);
    const identity = candidate => JSON.stringify(variables.map(variable => candidate[variable.key]));
    if (guidedDesignRestarts.some(candidate => candidate !== replacing && identity(candidate) === identity(validated))) {
      throw Error("Additional adaptive starts must be distinct from one another.");
    }
    const index = replacing ? guidedDesignRestarts.indexOf(replacing) : -1;
    if (replacing && index < 0) throw Error("Choose a current additional start to replace.");
    if (!replacing && guidedDesignRestarts.length >= 31) throw Error("Choose at most 31 additional adaptive starting points.");
    // A valid replacement can repair one stale point at a time after variables change.
    // The complete saved set is admitted again before any study is dispatched.
    if (replacing) guidedDesignRestarts[index] = validated; else guidedDesignRestarts.push(validated);
    changedGuidedDesignRestarts();
  } catch (e) { error(String(e.message || e)); }
}
function newGuidedDesignVariable(key = "linked_adjustment") {
  return { key, kind: "slash", axis: "x", at: "", multiplier: "1", values: "", dx: "", dy: "",
    lower: "", upper: "", initial: "", initialStep: "", minimumStep: "", pieces: [], vertices: [], controls: [] };
}
function ensureGuidedDesignVertices() {
  if (!source || guidedDesignVertexSource === source) return;
  const options = [], limit = 2048;
  // Bound picker allocation independently of pattern/solver admission. Other workflows need no vertex DOM.
  collect: for (const piece of source.pieces) {
    for (const vertex in piece.vertices || {}) {
      if (!Object.hasOwn(piece.vertices, vertex)) continue;
      if (options.length === limit) {
        guidedDesignVertexProblem = "The guided vertex selector supports up to 2048 original vertices. Use a complete design request for this larger source; slash-and-spread and other comparisons remain available.";
        break collect;
      }
      options.push([piece.id, vertex]);
    }
  }
  guidedDesignVertexSource = source; $("guidedDesignVertices").replaceChildren();
  $("guidedDesignVertexStatus").textContent = guidedDesignVertexProblem;
  $("guidedDesignVertexStatus").hidden = !guidedDesignVertexProblem;
  if (guidedDesignVertexProblem) return;
  for (const pair of options) {
    const option = document.createElement("option"); option.value = JSON.stringify(pair);
    option.textContent = `${pair[0]} / ${pair[1]}`; $("guidedDesignVertices").append(option);
  }
}
function curveControlCount(edge) {
  const count = edge?.curve?.type === "quad" ? 1 : edge?.curve?.type === "cubic" ? 2 : 0;
  return Array.isArray(edge?.curve?.c) && edge.curve.c.length === count ? count : 0;
}
function ensureGuidedControls() {
  if (!source || guidedControlSource === source) return;
  guidedControlSource = source;
  const picker = $("guidedDesignCurveControls");
  picker.replaceChildren();
  guidedControlProblem = "";
  let count = 0;
  outer: for (const piece of source.pieces) {
    for (const edge of Array.isArray(piece?.edges) ? piece.edges : []) {
      for (let index = 0; index < curveControlCount(edge); index++) {
        if (++count > 2048) {
          picker.replaceChildren();
          guidedControlProblem = "Use a complete design request for a pattern with more than 2048 curve controls.";
          break outer;
        }
        const option = document.createElement("option");
        option.value = JSON.stringify([piece.id, edge.id, index]);
        option.textContent = `${piece.id} / ${edge.id} / control ${index + 1}`;
        picker.append(option);
      }
    }
  }
  if (!count) guidedControlProblem = "This pattern has no quadratic or cubic edge controls.";
  $("guidedDesignControlStatus").textContent = guidedControlProblem;
}
function captureGuidedDesignVariable() {
  return { ...Object.fromEntries(Object.entries(guidedDesignFields).map(([field, id]) => [field, $(id).value])),
    pieces: Array.from($("guidedDesignPieces").selectedOptions, option => option.value),
    controls: guidedControlProblem ? [...(guidedDesignVariables[guidedDesignCurrent]?.controls || [])] :
      Array.from($("guidedDesignCurveControls").selectedOptions, option => option.value),
    vertices: guidedDesignVertexProblem ? [...(guidedDesignVariables[guidedDesignCurrent]?.vertices || [])] :
      Array.from($("guidedDesignVertices").selectedOptions, option => option.value) };
}
function loadGuidedDesignVariable() {
  const draft = guidedDesignVariables[guidedDesignCurrent];
  for (const [field, id] of Object.entries(guidedDesignFields)) $(id).value = draft[field];
  if (draft.kind === "move") ensureGuidedDesignVertices();
  if (draft.kind === "move_control") ensureGuidedControls();
  for (const [id, selected] of [["guidedDesignPieces", draft.pieces], ["guidedDesignVertices", draft.vertices], ["guidedDesignCurveControls", draft.controls]]) {
    const values = new Set(selected);
    for (const option of $(id).children) option.selected = values.has(option.value);
  }
  showGuidedDesignVariables();
}
function changeGuidedDesignVariables(change, changesRequest = true) {
  if (!source || !$("guidedDesign").checked) return;
  guidedDesignVariables[guidedDesignCurrent] = captureGuidedDesignVariable();
  change(); loadGuidedDesignVariable();
  if (changesRequest && guidedStudyMode()) invalidate(["study", "scenario"], true); else controls();
}
function showGuidedDesignVariables() {
  const parent = $("guidedDesignVariables"); parent.replaceChildren(); guidedDesignButtons.length = 0;
  guidedDesignVariables.forEach((draft, index) => {
    const row = document.createElement("div"), label = document.createElement("span"); row.className = "study-choice";
    label.textContent = `${index + 1}. ${draft.key || "Unnamed variable"}${index === guidedDesignCurrent ? " (editing)" : ""} — ${draft.kind === "move_control" ? "curve shaping" : draft.kind === "move" ? "vertex movement" : "slash and spread"} `;
    row.append(label);
    const action = (title, unavailable, change, changesRequest = true) => {
      const button = document.createElement("button"); button.type = "button"; button.textContent = title;
      button.disabled = !source || !$("guidedDesign").checked || unavailable;
      button.onclick = () => {
        if (!unavailable && guidedDesignVariables[index] === draft) changeGuidedDesignVariables(change, changesRequest);
      };
      guidedDesignButtons.push({ button, unavailable }); row.append(button);
    };
    action(`Edit ${draft.key}`, index === guidedDesignCurrent, () => { guidedDesignCurrent = index; }, false);
    action(`Move ${draft.key} earlier`, index === 0, () => {
      const current = guidedDesignVariables[guidedDesignCurrent];
      [guidedDesignVariables[index - 1], guidedDesignVariables[index]] = [guidedDesignVariables[index], guidedDesignVariables[index - 1]];
      guidedDesignCurrent = guidedDesignVariables.indexOf(current);
    });
    action(`Remove ${draft.key}`, guidedDesignVariables.length === 1, () => {
      const current = guidedDesignVariables[guidedDesignCurrent]; guidedDesignVariables.splice(index, 1);
      const retained = guidedDesignVariables.indexOf(current);
      guidedDesignCurrent = retained < 0 ? Math.min(index, guidedDesignVariables.length - 1) : retained;
    });
    parent.append(row);
  });
  refreshGuidedDesignRestartInputs();
}
$("guidedDesignAdd").onclick = () => {
  if (guidedDesignVariables.length >= 3) { error("Guided design supports at most three variables."); return; }
  changeGuidedDesignVariables(() => {
    let n = 2; while (guidedDesignVariables.some(variable => variable.key === `adjustment_${n}`)) n++;
    guidedDesignVariables.push(newGuidedDesignVariable(`adjustment_${n}`)); guidedDesignCurrent = guidedDesignVariables.length - 1;
  });
};
function guidedDesignVariableInputs(mode) {
  const drafts = guidedDesignVariables.map((draft, index) => index === guidedDesignCurrent ? captureGuidedDesignVariable() : draft);
  const finite = (raw, label) => {
    if (!raw.trim() || !Number.isFinite(Number(raw))) throw Error(`Supply a finite ${label}.`);
    return Number(raw);
  };
  return drafts.map(draft => {
    const domain = mode === "grid" ? { values: draft.values.split(",").map(raw => finite(raw, `listed value for ${draft.key}`)) } :
      { boundsMm: [finite(draft.lower, `lower bound for ${draft.key}`), finite(draft.upper, `upper bound for ${draft.key}`)],
        initialMm: finite(draft.initial, `initial value for ${draft.key}`), initialStepMm: finite(draft.initialStep, `initial step for ${draft.key}`),
        minimumStepMm: finite(draft.minimumStep, `minimum step for ${draft.key}`) };
    let sites;
    if (draft.kind === "slash") {
      const at = finite(draft.at, `cut coordinate for ${draft.key}`), multiplier = finite(draft.multiplier, `multiplier for ${draft.key}`);
      sites = draft.pieces.map(piece => ({ piece, axis: draft.axis, at_mm: at, multiplier }));
    } else if (draft.kind === "move") {
      ensureGuidedDesignVertices();
      if (guidedDesignVertexProblem) throw Error(guidedDesignVertexProblem);
      const dx = finite(draft.dx, `horizontal multiplier for ${draft.key}`), dy = finite(draft.dy, `vertical multiplier for ${draft.key}`);
      sites = draft.vertices.map(raw => {
        const pair = JSON.parse(raw);
        if (!Array.isArray(pair) || pair.length !== 2 || pair.some(id => typeof id !== "string") ||
          !Object.hasOwn(source.pieces.find(piece => piece.id === pair[0])?.vertices || {}, pair[1])) {
          throw Error("Choose an existing original piece and vertex for each movement.");
        }
        return { op: "move", piece: pair[0], vertex: pair[1], dx_multiplier: dx, dy_multiplier: dy };
      });
    } else if (draft.kind === "move_control") {
      ensureGuidedControls();
      if (guidedControlProblem) throw Error(guidedControlProblem);
      const dx = finite(draft.dx, `horizontal multiplier for ${draft.key}`), dy = finite(draft.dy, `vertical multiplier for ${draft.key}`);
      sites = draft.controls.map(raw => {
        const triple = JSON.parse(raw);
        if (!Array.isArray(triple) || triple.length !== 3 || typeof triple[0] !== "string" || typeof triple[1] !== "string") {
          throw Error("Choose an existing control on an original curved edge.");
        }
        const [piece, edge, control] = triple;
        const original = source.pieces.find(item => item.id === piece)?.edges?.find(item => item.id === edge);
        if (!Number.isInteger(control) || control < 0 || control >= curveControlCount(original)) {
          throw Error("Choose an existing control on an original curved edge.");
        }
        return { op: "move_control", piece, edge, control, dx_multiplier: dx, dy_multiplier: dy };
      });
    } else throw Error("Choose an alteration type.");
    return { key: draft.key, ...domain, sites };
  });
}
function guidedDesignInput(number, inScenario) {
  const mode = $("guidedDesignMode").value;
  if (!["grid", "adaptive"].includes(mode)) throw Error("Choose a listed grid or bounded adaptive discovery.");
  const variables = guidedDesignVariableInputs(mode);
  const common = { variables, maxDesigns: number("guidedDesignMax", "maximum retained altered designs"),
    ...(guidedDesignAfter.length ? { after: guidedDesignAfter.map(operation => ({ ...operation,
      ...(operation.seams ? { seams: [...operation.seams] } : {}) })) } : {}) };
  if (mode === "grid") return { ...common,
    ...(optionalNumberPresent("guidedDesignGridBudget", "grid screening allowance") ? { maxCandidates: number("guidedDesignGridBudget", "grid screening allowance") } : {}) };
  const objective = $("guidedDesignObjective").value;
  const materialKey = $("guidedDesignMaterial").value;
  const severalMaterials = ["consumer_pareto", "consumer_matrix_pareto"].includes(objective) && $("guidedDesignMultiple").checked;
  const materialKeys = severalMaterials ? Array.from($("guidedDesignMaterials").selectedOptions, option => option.value) : [];
  if (severalMaterials && (materialKeys.length < 2 || materialKeys.length > 16 ||
    [...guidedDesignNominations.values()].some(nomination => nomination.invalidated) ||
    materialKeys.some(key => guidedDesignNominations.get(key)?.source !== guidedDesignMaterialSource(key)))) {
    throw Error("Explicitly select 2–16 current frozen materials to guide tradeoff discovery.");
  }
  if (objective !== "fit_band_violation_mm" && !severalMaterials && (!guidedDesignNomination || guidedDesignNomination.invalidated ||
    guidedDesignNomination.key !== materialKey || guidedDesignNomination.source !== guidedDesignMaterialSource(materialKey))) {
    throw Error("Choose a current frozen material explicitly to guide adaptive discovery.");
  }
  const caseKey = inScenario && (!guidedScenarioMode() || guidedMatrixMode()) && ["consumer_comparison", "consumer_pareto"].includes(objective) ? $("guidedDesignCase").value : "";
  if (caseKey && (!guidedDesignCaseNomination || guidedDesignCaseNomination.invalidated ||
    guidedDesignCaseNomination.key !== caseKey || guidedDesignCaseNomination.source !== scenarioSourceIdentity())) {
    throw Error("Choose a current named scenario explicitly to guide adaptive discovery.");
  }
  const domainRestarts = number("guidedDesignDomainRestarts", "automatic starting-point count");
  return { ...common, mode, objective, maxEvaluations: number("guidedDesignEvaluations", "unique discovery trial allowance"),
    ...(domainRestarts === 0 ? {} : { domainRestarts }),
    ...($("guidedDesignInterpolate").checked ? { interpolateFitBands: true } : {}),
    ...(objective !== "fit_band_violation_mm" && $("guidedDesignRestore").checked && $("guidedDesignConstraintInterpolate").checked ?
      { interpolateConstraints: true } : {}),
    ...($("guidedDesignJoint").checked ? { polling: "axis_and_joint" } : {}),
    ...($("guidedDesignRestore").checked ? { constraintRestoration: "componentwise" } : {}),
    ...(guidedDesignRestarts.length ? { restartPointsMm: guidedDesignRestarts.map(point => ({ ...point })) } : {}),
    ...(objective === "fit_band_violation_mm" ? {} : severalMaterials ? { materialKeys } : { materialKey }), ...(caseKey ? { caseKey } : {}) };
}
function resetGuidedDesign() {
  ++guidedDesignAfterRead;
  $("guidedDesign").checked = false;
  $("guidedDesignPieces").replaceChildren();
  $("guidedDesignVertices").replaceChildren(); $("guidedDesignCurveControls").replaceChildren();
  guidedControlSource = null; guidedControlProblem = "";
  $("guidedDesignControlStatus").textContent = ""; $("guidedDesignControlStatus").hidden = true;
  guidedDesignAfter.length = 0; guidedDesignAfterSource = null; guidedDesignAfterProblem = "";
  for (const id of ["guidedDesignAfterSeam", "guidedDesignAfterPiece", "guidedDesignAfterSeams"]) $(id).replaceChildren();
  $("guidedDesignAfterKind").value = "true_seam"; $("guidedDesignAfterEnd").value = ""; $("guidedDesignAfterRatio").value = "";
  $("guidedDesignAfterSourceStatus").textContent = ""; $("guidedDesignAfterSourceStatus").hidden = true; showGuidedDesignAfter();
  guidedDesignVertexSource = null; guidedDesignVertexProblem = "";
  $("guidedDesignVertexStatus").textContent = ""; $("guidedDesignVertexStatus").hidden = true;
  guidedDesignRestarts.length = 0; guidedDesignRestartNames = []; guidedDesignRestartInputs.length = 0; showGuidedDesignRestarts();
  guidedDesignVariables.length = 0; guidedDesignVariables.push(newGuidedDesignVariable()); guidedDesignCurrent = 0;
  $("guidedDesignMode").value = "grid"; $("guidedDesignObjective").value = "fit_band_violation_mm";
  $("guidedDesignJoint").checked = false;
  $("guidedDesignInterpolate").checked = false;
  $("guidedDesignConstraintInterpolate").checked = false;
  $("guidedDesignDomainRestarts").value = "0";
  $("guidedDesignRestore").checked = false;
  guidedDesignNomination = null;
  guidedDesignNominations.clear(); $("guidedDesignMultiple").checked = false;
  guidedDesignCaseNomination = null; refreshGuidedDesignCases();
  $("guidedDesignMaterial").value = ""; $("guidedDesignEvaluations").value = ""; refreshGuidedDesignMaterials();
  $("guidedDesignMax").value = "1"; $("guidedDesignGridBudget").value = ""; loadGuidedDesignVariable();
}
function resetGuidedScenarios() {
  guidedScenarioDrafts.length = 0; guidedScenarioDraftSource = {};
  $("guidedScenarioCaseName").value = ""; showGuidedScenarioDrafts();
  guidedMotionKeyframes.length = 0; $("guidedScenarioMotion").checked = false; $("guidedMotionSource").value = "form";
  $("guidedMotionTurn").value = "";
  $("guidedMotionCarry").checked = false; $("guidedMotionCarryRadiusMm").value = "";
  $("guidedMotionPoseSampling").checked = false;
  $("guidedMotionWind").checked = false;
  for (const axis of ["X", "Y", "Z"]) $("guidedMotionWind" + axis).value = "";
  $("guidedMotionHeatInitialMode").value = "uniform"; guidedMotionHeatProfiles.clear(); showGuidedMotionHeatProfiles();
  $("guidedMotionHeatProfileInstance").value = ""; $("guidedMotionHeatProfileValues").value = "";
  for (const [domain, initials] of [["Heat", guidedMotionHeatInitials], ["Coverage", guidedMotionCoverageInitials]]) {
    const prefix = "guidedMotion" + domain; $(prefix).checked = false; initials.clear(); showGuidedMotionHeatInitials(domain);
    for (const [suffix] of guidedMotionHeating) $(prefix + suffix).checked = false;
    for (const suffix of ["Initial", "Instance", "InstanceInitial", "Inside", "Outside", "InsideFilm", "OutsideFilm"]) $(prefix + suffix).value = "";
  }
  ++waterAmbientBindRead;
  $("guidedMotionWaterMode").value = "none"; $("guidedMotionWaterMechanical").checked = false;
  $("guidedMotionWaterSupply").checked = false; $("guidedMotionWaterDonor").checked = false;
  $("guidedMotionWaterAmbientMode").value = "none";
  guidedMotionWaterAmbientIntervals.clear();
  $("guidedMotionCompression").checked = false; $("guidedMotionCompressionFile").value = "";
  $("guidedMotionCompressionTarget").value = "transient_surface";
  roundFiles.delete("guidedMotionCompressionFile");
  for (const id of [...guidedMotionLiquidSources.map(([, , file]) => file), "guidedMotionWaterMechanicsFile",
    "guidedMotionWaterSupplyFile", "guidedMotionWaterDonorFile", "guidedMotionWaterAmbientFile", "guidedMotionWaterAmbientIntervalFile"]) {
    $(id).value = ""; roundFiles.delete(id);
  }
  syncGuidedMotionWaterAmbientIntervals();
  $("guidedMotionExposedMode").value = "";
  for (const suffix of ["Inside", "Outside", "InsideFilm", "OutsideFilm"]) $("guidedMotionExposed" + suffix).value = "";
  $("guidedMotionTime").value = ""; $("guidedMotionArm").value = "";
  $("guidedMotionIndependentArms").checked = false;
  $("guidedMotionArmLeft").value = ""; $("guidedMotionArmRight").value = "";
  $("guidedMotionElbows").checked = false;
  $("guidedMotionElbowLeft").value = ""; $("guidedMotionElbowRight").value = "";
  $("guidedMotionTranslate").checked = false; $("guidedMotionRotate").checked = false;
  for (const axis of ["X", "Y", "Z"]) {
    $("guidedMotionRoot" + axis).value = "0"; $("guidedMotionRotation" + axis).value = "0";
  }
  $("guidedMotionLegs").value = "standing"; $("guidedMotionLegFraction").value = "1";
  for (const [suffix] of legJointFields) $("guidedMotionLeg" + suffix).value = "";
  showGuidedMotionKeyframes();
  $("guidedMaterialStrain").checked = false; $("guidedMaterialStrainScope").value = "all";
  $("guidedMaterialStrainInstances").value = "";
  guidedMaterialStrainRegions.clear(); showGuidedMaterialStrainRegions();
  for (const id of ["guidedMaterialStrainRegionName", "guidedMaterialStrainRegionInstance", "guidedMaterialStrainRegionPolygon"]) $(id).value = "";
  $("guidedContactLoads").checked = false; $("guidedContactLoadsScope").value = "all";
  $("guidedContactLoadsInstances").value = "";
  guidedContactRegions.clear(); showGuidedContactRegions();
  for (const id of ["guidedContactRegionName", "guidedContactRegionInstance", "guidedContactRegionPolygon"]) $(id).value = "";
  guidedRegionalObjectives.clear(); showGuidedRegionalObjectives();
  $("guidedRegionalObjectiveName").value = "";
  $("guidedRegionalObjectiveMetric").value = "max_warp_green_strain";
  $("guidedRegionalObjectiveDirection").value = "minimize";
  guidedRegionalConstraints.clear(); showGuidedRegionalConstraints();
  for (const id of ["guidedRegionalName", "guidedRegionalMinimum", "guidedRegionalMaximum"]) $(id).value = "";
  $("guidedRegionalMetric").value = "max_warp_green_strain";
  guidedCoverageLayers.clear(); guidedCoverageInterfaces.clear(); showGuidedCoverageTopology();
  for (const id of [...guidedCoverageFields, ...guidedCoverageDraftFields]) $(id).value = "";
  for (const prefix of ["heatExterior", "guidedCoverageExterior", ...motionExteriorPrefixes]) for (const suffix of exteriorSuffixes) {
    const field = $(prefix + suffix);
    if (["Enabled", "AllowEstimates", "GrayConsent"].includes(suffix)) field.checked = false;
    else field.value = suffix === "Radiation" ? "none" : "";
  }
  for (const prefix of ["guidedCoverageBare", "guidedMotionCoverageBare"]) for (const suffix of filmSuffixes) $(prefix + suffix).value = "";
  $("guidedCoverageCells").value = "1"; $("guidedCoverageSource").value = "file";
  for (const [, id] of guidedTransportSources) $(id).checked = false;
}
function installPattern(raw, label, garments = [], data = parsePattern(raw)) {
  resetGuidedScenarios();
  resetGuidedDesign();
  source = data; sourceText = raw;
  $("patternName").textContent = `${label}: ${data.pieces.length} source pieces. Original retained.`;
  const group = (key, label, ids) => {
    outfitTargets.set(key, ids);
    const option = document.createElement("option"); option.value = key; option.textContent = label;
    $("target").append(option);
  };
  if (garments.length) {
    group("@outfit", "Every source piece in this outfit", data.pieces.map(p => p.id));
    garments.forEach((garment, i) => group(`@garment:${i}`, `${garment.id} — every source piece`, Object.values(garment.pieces)));
  }
  for (const p of data.pieces) {
    for (const target of ["target", "combinationPieces", "studyPieces", "benchTrioPieces", "guidedDesignPieces"]) {
      const o = document.createElement("option"); o.value = p.id; o.textContent = p.id; $(target).append(o);
    }
  }
}
async function loadStudioExample() {
  const revision = ++studioRevision, generation = epoch;
  try {
    const response = await fetch(new URL("./atelier-assets/bolero.json", import.meta.url));
    if (!response.ok) throw Error("The bundled bolero pattern could not be opened.");
    const raw = await response.text();
    if (revision !== studioRevision || generation !== epoch || pending) return;
    clearRoundSources(); resetPatternInput(); $("patternFile").value = "";
    installPattern(raw, "Studio bolero");
    $("materialPdf").hidden = false;
    const transfer = new DataTransfer();
    transfer.items.add(new File([JSON.stringify({copies: 1, gap_mm: 4, edge_margin_mm: 10, end_margin_mm: 10,
      nesting: {passes: 2, work_limit: 2500000}})], "bolero-roll-options.json", {type: "application/json"}));
    $("cutOptions").files = transfer.files;
    $("rollOptionsMode").value = "file"; clear(["rollOptionsDraft"]);
    $("query").value = "linen";
    invalidateThermalSelection();
    $("selection").value = text({id: studioLinen, allow_estimates: false});
    controls();
    await execute("catalog", revision);
  } catch (e) {
    if (revision === studioRevision) { error(String(e.message || e)); controls(); }
  }
}
$("loadMaterialExample").onclick = loadStudioExample;
for (const event of ["input", "change", "click"]) document.addEventListener(event, e => {
  if (e.isTrusted && e.target.closest("main :is(input,select,textarea,button)") && e.target.id !== "loadMaterialExample") {
    ++studioRevision; openStudioExample = false;
  }
}, true);
function installDerivedPattern(raw, label) {
  const data = parsePattern(raw), retainedOutfit = outfit;
  const garments = retainedOutfit ? JSON.parse(retainedOutfit.composition_json).garments : [];
  resetPatternInput(false, true);
  ++roundRead; roundToken = null; window.opener = null;
  roundFiles.delete("patternFile"); $("patternFile").value = "";
  clearSavedRoundLinks();
  installPattern(raw, label, garments, data);
  outfit = retainedOutfit;
  if (outfit) $("selfContact").checked = true;
  if (roundFiles.size) $("roundImportText").textContent =
    "A derived pattern is now the current pattern. Received measurement, fit and body snapshots remain selected. Review them before recomputing this pattern.";
}
function resetPatternInput(keepImport = false, keepFitTargets = false) {
  $("materialPdf").hidden = true;
  cancelPhotoReturn();
  forgetSavedStudy();
  ++patternRead; source = null; sourceText = null; outfit = null; adoptedImport = false;
  $("bodyFitConsent").checked = false;
  defaultChange = null; pieceChanges.clear(); resetInterfaces();
  elasticTargetIds = []; $("elasticInstances").replaceChildren(); resetElastic(); edits();
  outfitTargets.clear();
  combinationGroups.clear(); showCombinations(); $("combinationPieces").replaceChildren();
  studyCandidates.length = 0; studyCandidateSequence = 0; showStudyCandidates(); $("studyPieces").replaceChildren();
  $("benchTrioPieces").replaceChildren();
  resetGuidedScenarios(); resetGuidedDesign();
  if (!keepFitTargets) resetGuidedFit();
  invalidate(["bodyCheck", "bind", ...boundOperations, "benchTrio", "study", "scenario", "outfit", ...(keepImport ? [] : ["garmentcode"])]);
  $("patternName").textContent = "No pattern loaded.";
  $("target").replaceChildren(); const base = document.createElement("option"); base.value = "";
  base.textContent = "Pattern default (preserve explicit piece choices)"; $("target").append(base);
  return patternRead;
}
$("patternFile").onchange = async () => {
  clearRoundSources();
  const rev = resetPatternInput();
  try { const raw = await read("patternFile"), data = JSON.parse(raw); if (rev !== patternRead) return;
    if (data.schema === "ftx-outfit-drape/1") {
      const id = ++sequence; pending = { id, op: "outfit" };
      $("status").textContent = "Preparing source-qualified garments and contact pairs…";
      controls(); worker.postMessage({ type: "outfit", request: id, outfitRequest: raw });
      return;
    }
    installPattern(raw, $("patternFile").files[0].name);
    controls();
  } catch (e) { if (rev === patternRead) { source = null; error(String(e.message || e)); controls(); } }
};
$("assign").onclick = () => {
  if (!inspected || !source || pending) return;
  clear(["stagedInterfaces"]);
  const target = $("target").value;
  if (target === "") defaultChange = inspected;
  else if (outfitTargets.has(target)) for (const id of outfitTargets.get(target)) pieceChanges.set(id, inspected);
  else pieceChanges.set(target, inspected);
  edits(); invalidate(["bind", ...boundOperations]);
};
$("reset").onclick = () => { defaultChange = null; pieceChanges.clear(); resetInterfaces(); resetElastic(); edits(); invalidate(["bind", ...boundOperations]); };
$("elasticInstances").addEventListener("change", () => invalidate(["stageElastic"], true));
$("clearElastic").onclick = () => { resetElastic(); edits(); invalidate(["stageElastic", "bind", ...boundOperations]); };
$("useTreatment").onclick = () => {
  if (!ready || !preparedTreatment || pending) return;
  try {
    installDerivedPattern(preparedTreatment, "Derived treatment pattern");
    $("status").textContent = "Derived pattern loaded. Review the current body, fit and process inputs, then Freeze selections and bind to recompute its consumers.";
    controls();
  } catch (e) { error(String(e.message || e)); controls(); }
};
$("useGarmentcodeFit").addEventListener("change", () => {
  if (patternTransfer?.op === "garmentcode") patternTransfer.payload = null;
});
$("checkGarmentcode").onclick = () => {
  if (!ready || pending || !preparedImport) return;
  const {pattern_json, fit_spec_json, source_sha256, annotations_sha256} = preparedImport;
  const useFit = $("useGarmentcodeFit").checked;
  if (useFit && typeof fit_spec_json !== "string") { error("This import has no supplied fit specification."); return; }
  openPatternWorkbench(pattern_json, source_sha256, {
    annotations_sha256, fit: useFit ? new Blob([fit_spec_json], {type:"application/json"}) : null
  }, "garmentcode");
};
$("useGarmentcode").onclick = () => {
  if (!preparedImport || pending) return;
  const { pattern_json: raw, fit_spec_json: fit } = preparedImport;
  const useFit = $("useGarmentcodeFit").checked;
  if (useFit && typeof fit !== "string") { error("This import has no supplied fit specification."); return; }
  clearRoundSources();
  resetPatternInput(true); preparedImport = null;
  $("useGarmentcodeFit").checked = false;
  $("patternFile").value = "";
  installPattern(raw, "Imported GarmentCode pattern — REVIEW_REQUIRED");
  adoptedImport = true;
  if (useFit) {
    selectedImportFit = fit; roundFiles.set("fit", fit); $("fit").value = "";
    $("fitSource").value = "file";
    $("importFitNote").hidden = false;
    link("importFit", $("importFitFiles"), { name: "fit_spec.json", text: fit, mime: "application/json" });
  }
  $("status").textContent = "Imported pattern loaded for review. " +
    (useFit ? "The supplied fit specification is selected. " : "") +
    "Assign materials and freeze selections to recompute its consumers. Conversion does not establish fit.";
  controls();
};
function invalidateGarmentcode() {
  if (adoptedImport) {
    clearImportFit();
    resetPatternInput();
    $("patternName").textContent = "Imported pattern withdrawn. Convert the changed inputs and review the new result before adopting it.";
  } else invalidate(["garmentcode"]);
}
for (const id of ["garmentcodeSource", "garmentcodeAnnotations"]) $(id).addEventListener("change", invalidateGarmentcode);
$("garmentcodeArcs").addEventListener("change", invalidateGarmentcode);
for (const id of ["garmentcodeArcSagitta", "garmentcodeArcLength"]) $(id).addEventListener("input", invalidateGarmentcode);
$("clearGarmentcodeAnnotations").onclick = () => { $("garmentcodeAnnotations").value = ""; invalidateGarmentcode(); };
$("addCombination").onclick = () => {
  if (!inspected || !source || pending) return;
  try {
    const key = $("combinationGroup").value.trim(), choice = $("combinationChoice").value.trim();
    if (!key || !choice) throw Error("Name both the material group and its choice.");
    const target = $("combinationScope").value === "default" ? { scope: "default" } :
      { scope: "pieces", ids: [...$("combinationPieces").children].filter(o => o.selected).map(o => o.value).sort() };
    if (target.scope === "pieces" && !target.ids.length) throw Error("Select source pieces for this group.");
    const old = combinationGroups.get(key);
    if (!old && combinationGroups.size >= 8) throw Error("Use at most eight material choice groups.");
    if (old && JSON.stringify(old.target) !== JSON.stringify(target)) throw Error("A group's choices must share the same target. Remove that group's choices before changing its pieces.");
    for (const [other, group] of combinationGroups) {
      if (other === key) continue;
      if (target.scope === "default" && group.target.scope === "default") throw Error("Only one group may change the pattern default.");
      if (target.scope === "pieces" && group.target.scope === "pieces" && target.ids.some(id => group.target.ids.includes(id))) {
        throw Error("Source-piece groups must be disjoint.");
      }
    }
    const choices = new Map(old?.choices || []); choices.set(choice, inspected);
    let count = choices.size;
    for (const [other, group] of combinationGroups) if (other !== key) count *= group.choices.size;
    if (count > 32) throw Error("These choices exceed the limit of 32 complete combinations. Remove a choice first.");
    combinationGroups.set(key, { target, choices }); showCombinations(); invalidate(["study", "scenario"]);
  } catch (e) { error(String(e.message || e)); controls(); }
};
$("clearCombinations").onclick = () => { combinationGroups.clear(); showCombinations(); invalidate(["study", "scenario"]); };
$("combinationMode").addEventListener("change", () => invalidate(["study", "scenario"]));
$("combinationInterfaces").addEventListener("change", () => invalidate(["study", "scenario"]));
$("clearInterfaces").onclick = () => { resetInterfaces(); edits(); invalidate(["bind", ...boundOperations]); };
$("interfacesFile").onchange = async () => {
  clear(["stagedInterfaces"]);
  const rev = ++interfaceRead; interfaceChange = null; interfaceReady = false;
  edits(); invalidate(["bind", ...boundOperations]);
  $("interfacesSummary").textContent = "Reading replacement interface evidence…";
  if (!has("interfacesFile")) { resetInterfaces(); controls(); return; }
  try {
    const raw = await read("interfacesFile"); if (rev !== interfaceRead) return;
    const pairs = JSON.parse(raw);
    if (!Array.isArray(pairs)) throw Error("Replacement interfaces must be a JSON list; [] explicitly removes all original pairs.");
    // Keep the authored numerical JSON. Rust validates evidence and exact final material identities.
    interfaceChange = raw; interfaceReady = true;
    $("interfacesSummary").textContent = `Replace the complete interface table with ${pairs.length} supplied pair(s). Freeze checks their sources and assigned material identities.`;
    edits(); controls();
  } catch (e) {
    if (rev !== interfaceRead) return;
    $("interfacesSummary").textContent = "Replacement evidence is unavailable; binding and saving a configuration are disabled until corrected or cleared.";
    error(String(e.message || e)); controls();
  }
};
for (const id of [...originDomainFields.flat(), ...originRationaleFields, "originEstimates"]) {
  $(id).addEventListener(id === "originEstimates" ? "change" : "input", () => {
    if (preparedBy === "linearizeOrigin") {
      invalidateThermalSelection();
      ++selectionRead; preparedBy = null; inspected = null;
      $("selection").value = originSource?.selectionJson || "";
      $("detail").textContent = ""; $("capabilities").replaceChildren();
    }
    invalidate(["linearizeOrigin"], true);
  });
}
for (const key of KIT_FIELDS) for (const event of ["input", "change"]) {
  $("kit" + key).addEventListener(event, () => invalidate(["benchKit", "benchCheckDesign"], true));
}
for (const key of ["RollWidth","RollGap","RollMargin","Finite","StockId","StockLength","StockStep"]) for (const event of ["input","change"]) {
  $("kit" + key).addEventListener(event, () => invalidate(["benchKit"], true));
}
$("benchOpenSource").onclick = loadBenchObservations;
$("benchPhotoFile").addEventListener("change", () => { clearBenchPhotoReturn(); controls(); });
$("benchPhotoClear").onclick = () => { clearBenchPhotoReturn(); controls(); };
$("benchPhotoConsent").addEventListener("change", () => { ++benchObservationRead; controls(); });
$("benchPhotoApply").onclick = () => fillBenchPhoto(false);
$("benchPhotoUndo").onclick = () => fillBenchPhoto(true);
$("benchAttachPartner").onclick = () => {
  try {
    attachBenchPartner(benchObservationSource, inspected);
    benchObservationIdentity(benchObservationSource.document);
    invalidateBenchObservations();
  } catch (e) { error(e.message); }
};
$("benchDetachPartner").onclick = () => {
  try {
    detachBlankPartner(benchObservationSource, benchObservationFields());
    $("benchAdmitPair").checked = false;
    benchObservationIdentity(benchObservationSource.document);
    invalidateBenchObservations();
  } catch (e) { error(e.message); }
};
$("benchAdmitPair").addEventListener("change", () => invalidateBenchObservations());
$("benchPractice").addEventListener("change", () => {
  if (!benchObservationSource || !$("benchPractice").checked) return;
  benchObservationSource.document.synthetic_lab_only = true;
  benchObservationIdentity(benchObservationSource.document);
  invalidateBenchObservations();
});
$("benchUseGenerated").onclick = () => {
  const file = benchGeneratedTemplates[Number($("benchGeneratedTemplate").value)];
  if (!file) return;
  const kind = $("benchKitPreset").value === "specimen" ? "specimen" : "template";
  try { installBenchObservations(openBenchObservations(file.text, file.draft ? "observations" : kind)); }
  catch (e) { error(String(e.message || e)); }
};
$("benchSaveObservations").onclick = () => {
  try {
    const raw = buildBenchObservations(benchObservationSource, benchObservationFields(), { complete: false });
    clear(["benchObservationSave"]);
    link("benchObservationSave", $("benchObservationFiles"), { name: "bench-observations.json", text: raw, mime: "application/json" });
    $("benchObservationSaveStatus").textContent = "Saved current readings. Blank fields remain incomplete; native ingestion has not qualified this record.";
  } catch (e) { error(String(e.message || e)); }
};
$("benchObservationMode").addEventListener("change", () => { clearBenchPhotoReturn(); invalidateBenchObservations(); });
$("benchIngestRequest").addEventListener("change", () => {
  $("benchObservationMode").value = "file"; clearBenchPhotoReturn(); invalidateBenchObservations();
});
for (const id of ["benchObservationSource", "benchOpenKind"]) $(id).addEventListener("change", () => {
  ++benchObservationRead; controls();
});
for (const [key] of BENCH_FIELDS) for (const event of ["input", "change"]) {
  $("bench" + key).addEventListener(event, () => {
    if (key === "StripRows") clearBenchPhotoReturn();
    invalidateBenchObservations();
  });
}
for (const event of ["input", "change"]) $("benchMassRows").addEventListener(event, () => {
  invalidateBenchObservations();
  previewBenchScale();
});
$("benchObservedConsent").addEventListener("change", () => invalidateBenchObservations(false));
$("rollOptionsMode").addEventListener("change", () => { clear(["rollOptionsDraft"]); invalidate(["cut", "price"], true); });
for (const suffix of rollOptionFields) for (const event of ["input", "change"]) {
  $("roll" + suffix).addEventListener(event, () => {
    clear(["rollOptionsDraft"]);
    if (rollOptionsMode() === "form") invalidate(["cut", "price"], true); else controls();
  });
}
$("saveRollOptions").onclick = () => {
  try {
    const text = authoredRollOptions();
    clear(["rollOptionsDraft"]);
    link("rollOptionsDraft", $("rollOptionsFiles"), { name: "roll-options.json", text, mime: "application/json" });
  } catch (e) { error(String(e.message || e)); }
};
function withdrawPressure() {
  $("pressureError").textContent = "";
  if (preparedBy !== "pressure" && $("selection").value !== pressureSource?.selection) return;
  $("selection").value = "";
  invalidateThermalSelection();
  resetOriginSource();
  ++selectionRead; preparedBy = null; inspected = null;
  $("detail").textContent = ""; $("capabilities").replaceChildren();
}
$("pressureHeat").onclick = useSteadySelection;
for (const id of ["compressionRequest", "compressionLayer", "pressureChoice", "pressureTarget"]) {
  $(id).addEventListener(id === "compressionLayer" || id === "pressureTarget" ? "input" : "change", () => {
    withdrawPressure();
    if (id === "compressionRequest" || id === "compressionLayer") pressureSource = null;
    invalidate(["pressure"]);
  });
}
const recoveryInputs = ["recoveryTolerance", "recoveryZero", ...[1,2,3,4].flatMap(i => ["recoveryName" + i, "recoveryTimes" + i])];
for (const [id, operation] of [["calibrationRequest", "calibrate"],
  ["calibrationMode", "calibrate"], ["calibrationEstimates", "calibrate"], ["stripFitRequest", "stripFit"], ["cylinderFitRequest", "cylinderFit"],
  ["compareRecovery", "calibrate"], ["recoveryChoice", "calibrate"], ...recoveryInputs.map(id => [id, "calibrate"])]) {
  $(id).addEventListener(recoveryInputs.includes(id) ? "input" : "change", () => {
    if (recoveryInputs.includes(id) || ["calibrationRequest", "calibrationMode", "compareRecovery"].includes(id)) $("recoveryChoice").value = "";
    if (preparedBy === operation) {
      if (operation === "calibrate") {
        $("selection").value = "";
        invalidateThermalSelection();
      }
      resetOriginSource();
      ++selectionRead; preparedBy = null; inspected = null;
      $("detail").textContent = ""; $("capabilities").replaceChildren();
    }
    invalidate([operation]);
  });
}
function supplementalChanged(resetConsent) {
  if (roundReader) ++roundRead;
  if (resetConsent) $("supplementalConsent").checked = false;
  $("bodyFitConsent").checked = false;
  invalidate(["bodyCheck", "exports", "fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies("measurements")], true);
}
function cancelPhotoReturn() {
  if (!photoTransfer) return;
  photoTransfer.target.postMessage({type:"ftx-materials-photo-cancelled",token:photoTransfer.token},new URL(import.meta.url).origin);
  photoTransfer = null;
  $("photoEvidenceNote").textContent = "Photo return cancelled. Open the photo tool again or add a downloaded file.";
}
function clearPhotoEvidence() {
  cancelPhotoReturn(); photoEvidence = null; photoProblem = null;
  clear(["photoEvidence"]); $("photoEvidenceFiles").replaceChildren(); $("photoEvidenceNote").hidden = true;
}
function openPhotoTab(current, strip = false) {
  if (current && !current.target.closed) { error("Finish or close the current photo tab before opening another."); return; }
  const token = Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,"0")).join("");
  const url = new URL("photo.html",import.meta.url); url.searchParams.set("materialsReturn",token);
  if (strip) url.searchParams.set("strip","1");
  const target = window.open(url.href,"_blank");
  if (!target) { error("Photo popup blocked. Open the photo tool and add its downloaded photo-measurements.json instead."); return; }
  return {target,token};
}
$("benchPhotoOpen").onclick = () => {
  const transfer = openPhotoTab(benchPhotoTransfer, true);
  if (!transfer) return;
  clearBenchPhotoReturn();
  $("benchPhotoFile").value = "";
  benchPhotoTransfer = transfer;
  $("benchPhotoReturn").textContent = "Waiting for the loaded strip distances. Choose Return to strip recorder in the photo tab.";
  controls();
};
$("openPhoto").onclick = () => {
  const transfer = openPhotoTab(photoTransfer);
  if (!transfer) return;
  clearPhotoEvidence(); photoTransfer = transfer; supplementalChanged(true);
  $("photoEvidenceNote").hidden = false;
  $("photoEvidenceNote").textContent = "Waiting for the photo tool. Return current records there, then review the same-wearer confirmation here. Clear additional measurements cancels this return.";
};
async function receiveBenchPhoto(transfer, records, origin) {
  if (transfer.reading) return;
  transfer.reading = true;
  try {
    if (!(records instanceof Blob)) throw Error("Strip photo return cancelled.");
    const text = await benchFileText(records);
    if (benchPhotoTransfer !== transfer) return;
    const reading = benchStripPhoto(benchObservationSource.document, $("benchStripRows").value, JSON.parse(text), {preview:true});
    link("benchPhoto",$("benchPhotoLinks"),{name:"photo-measurements.json",bytes:records,mime:"application/json"});
    $("benchPhotoReturn").textContent = `${reading.id} · ${reading.load_n} N · ${benchPhotoDistances(reading)}. Review the report before filling this row.`;
    $("benchPhotoConsent").checked = false;
    benchPhotoTransfer = null;
    benchPhotoReport = records;
    transfer.target.postMessage({type:"ftx-materials-photo-received",token:transfer.token},origin);
  } catch (e) {
    if (benchPhotoTransfer !== transfer) return;
    clearBenchPhotoReturn();
    $("benchPhotoError").textContent = e.message + " Existing readings kept.";
  }
  controls();
}
window.addEventListener("message",event=>{
  // The receiving tab owns the destination. No strip report enters wearer evidence.
  const strip = benchPhotoTransfer && event.source === benchPhotoTransfer.target;
  const transfer = strip ? benchPhotoTransfer : photoTransfer, m = event.data, origin = new URL(import.meta.url).origin;
  if (!transfer || event.origin !== origin || event.source !== transfer.target || m?.token !== transfer.token) return;
  if (m.type === "ftx-photo-records-offer" && !transfer.offered) {
    transfer.offered = true; transfer.target.postMessage({type:"ftx-photo-records-ready",token:transfer.token},origin); return;
  }
  if (m.type !== "ftx-photo-records-cancelled" && !(m.type === "ftx-photo-records" && transfer.offered)) return;
  if (strip) {
    if (m.type === "ftx-photo-records-cancelled") { clearBenchPhotoReturn(); controls(); return; }
    return receiveBenchPhoto(transfer, m.records, origin);
  }
  photoTransfer = null; supplementalChanged(true);
  if (m.type === "ftx-photo-records-cancelled" || !(m.records instanceof Blob) || m.records.size > 16*1024*1024) {
    photoProblem = "Photo return refused or changed. Clear additional measurements, then measure again or add a downloaded file.";
    $("photoEvidenceNote").textContent = photoProblem;
    transfer.target.postMessage({type:"ftx-materials-photo-cancelled",token:transfer.token},origin); return;
  }
  photoEvidence = m.records;
  link("photoEvidence",$("photoEvidenceFiles"),{name:"photo-measurements.json",bytes:photoEvidence,mime:"application/json"});
  $("photoEvidenceNote").textContent = "Photo records received. Review the original download and confirm this same wearer before checking. They remain PHOTO_ESTIMATED; readiness and physical fit remain separate.";
  transfer.target.postMessage({type:"ftx-materials-photo-received",token:transfer.token},origin);
});
$("supplementalFiles").addEventListener("change", () => supplementalChanged(true));
$("supplementalConsent").addEventListener("change", () => supplementalChanged(false));
$("clearSupplemental").onclick = () => { clearPhotoEvidence(); $("supplementalFiles").value = ""; supplementalChanged(true); };
$("microclimateMode").addEventListener("change", () => invalidate(["microclimate"], true));
$("microclimateTarget").addEventListener("change", () => { $("microclimateReplace").checked = false; controls(); });
$("microclimateReplace").addEventListener("change", controls);
$("microclimateApply").onclick = applyMicroclimateExterior;
for (const suffix of microclimateFields) for (const event of ["input", "change"]) {
  $("microclimate" + suffix).addEventListener(event, () => {
    if (microclimateMode() === "form") invalidate(["microclimate"], true); else controls();
  });
}
$("viscoMode").addEventListener("change", () => invalidate(["lowerVisco"], true));
for (const suffix of viscoFields) for (const event of ["input", "change"]) {
  $("visco" + suffix).addEventListener(event, () => {
    if (viscoMode() === "form") invalidate(["lowerVisco"], true); else controls();
  });
}
for (const id of ["exchangeSource", "exchangeReport"]) {
  $(id).addEventListener("change", () => invalidate(exchangeOps, true));
}
for (const [id, keys] of Object.entries({ measurements:["bodyCheck","exports","fold","heat","vaporSurface","coverage"], fit:["exports","fold","heat","vaporSurface","coverage"],
  body:["bodyCheck","fold","heat","vaporSurface","coverage"], selfContact:["fold","heat","vaporSurface","coverage"], twoStart:["fold","heat","vaporSurface","coverage"], cutOptions:["cut","price"], quotes:["price"], market:["price"],
  drapeLegs:["fold","heat","vaporSurface","coverage"], drapeLegFraction:["fold","heat","vaporSurface","coverage"], drapeHipDeg:["fold","heat","vaporSurface","coverage"],
  drapeSkinning:["fold","heat","vaporSurface","coverage"], drapeHands:["fold","heat","vaporSurface","coverage"], drapeFeet:["fold","heat","vaporSurface","coverage"], drapeHandPose:["fold","heat","vaporSurface","coverage"], drapeThumbPose:["fold","heat","vaporSurface","coverage"],
  drapeNewtonStrategy:["fold","heat","vaporSurface","coverage"], drapeNedoIterations:["fold","heat","vaporSurface","coverage"], drapeNedoWeightsFile:["fold","heat","vaporSurface","coverage","scenario"], drapeIntegrator:["fold","heat","vaporSurface","coverage"], drapeRhoInf:["fold","heat","vaporSurface","coverage"], maxSettleSteps:["fold","heat","vaporSurface","coverage"], elasticHoldSteps:["fold","heat","vaporSurface","coverage"], drapeElasticEa:["fold","heat","vaporSurface","coverage"], drapeSpacing:["fold","heat","vaporSurface","coverage"],
  splitTimeSteps:["fold","heat","vaporSurface","coverage"], timeMaxHalvings:["fold","heat","vaporSurface","coverage"], timeMaxTrials:["fold","heat","vaporSurface","coverage"],
  customDrapeSchedule:["fold","heat","vaporSurface","coverage"], drapeStepS:["fold","heat","vaporSurface","coverage"], drapeSewSteps:["fold","heat","vaporSurface","coverage"], drapeDrapeSteps:["fold","heat","vaporSurface","coverage"], drapeNewtonTol:["fold","heat","vaporSurface","coverage"],
  staticEquilibrium:["fold","heat","vaporSurface","coverage"], staticTolMm:["fold","heat","vaporSurface","coverage"], staticMaxNewton:["fold","heat","vaporSurface","coverage"],
  ...Object.fromEntries(REALISM_SUFFIXES.map(suffix => ["drape" + suffix, ["fold", "heat", "vaporSurface", "coverage"]])),
  stockRequest:["stock","stockIdentities","stockPrice"], stockPricing:["stockPrice"], cutJobRequest:["cutJob"], sewOptions:["sew"], sewOptimize:["sew"], heatConditions:["heat"], map:["coverage"], coverageConditions:["coverage"], vaporRequest:["vapor"], microclimateRequest:["microclimate"], viscoRequest:["lowerVisco"],
  stripAcquisitionRequest:["stripAcquisition"], stripExperimentRequest:["stripExperiment"],
  benchKitPreset:["benchKit","benchCheckDesign"], benchKitRequest:["benchKit"], benchCheckDesignRequest:["benchCheckDesign"],
  stripHistoryRequest:["stripHistory"], cylinderExperimentRequest:["cylinderExperiment"], vaporSurfaceConditions:["vaporSurface"],
  treatmentRequest:["treatment"], screenRequest:["screen"], studyRequest:["study","scenario"], scenarioRequest:["scenario"], scenarioBody:[] })) {
  $(id).addEventListener("change", () => {
    if (id === "treatmentRequest") ++guidedDesignAfterRead;
    if (Object.hasOwn(sheetConditionForms, id) && sheetConditionsMode(id) !== "file") { controls(); return; }
    let scenarioCasesLoading;
    if (id === "stockRequest") {
      selectedStockRequest = null; clear(["selectedStock"]);
      $("selectedStockFiles").replaceChildren(); $("selectedStockNote").hidden = true;
    }
    if (id === "studyRequest") $("studyMode").value = "file";
    if (id === "cutOptions") { $("rollOptionsMode").value = "file"; clear(["rollOptionsDraft"]); }
    if (id === "microclimateRequest") $("microclimateMode").value = "file";
    if (id === "viscoRequest") $("viscoMode").value = "file";
    if (id === "screenRequest") $("screenMode").value = "file";
    if (id === "scenarioRequest") {
      $("scenarioMode").value = "file";
      scenarioCasesLoading = loadGuidedScenarioCases();
    }
    if (id === "measurements" || id === "body") cancelPhotoReturn();
    if (id === "fit") { clearImportFit(); $("fitSource").value = "file"; }
    if (id === "measurements") $("supplementalConsent").checked = false;
    if (id === "measurements" || id === "body") $("bodyFitConsent").checked = false;
    if (["measurements", "fit", "body", "selfContact", "twoStart", "drapeLegs", "drapeLegFraction", "drapeHipDeg", "drapeSkinning", "drapeHands", "drapeFeet", "drapeHandPose", "drapeThumbPose", "drapeNewtonStrategy", "drapeNedoIterations", "drapeNedoWeightsFile", "drapeIntegrator", "drapeRhoInf", "maxSettleSteps", "elasticHoldSteps", "drapeElasticEa", "drapeSpacing",
      "splitTimeSteps", "timeMaxHalvings", "timeMaxTrials", "customDrapeSchedule", "drapeStepS", "drapeSewSteps", "drapeDrapeSteps", "drapeNewtonTol",
      "staticEquilibrium", "staticTolMm", "staticMaxNewton", ...REALISM_SUFFIXES.map(suffix => "drape" + suffix)].includes(id)) {
      ++roundRead; roundToken = null; window.opener = null; roundFiles.delete(id);
      if (id === "measurements" || id === "fit") clearSavedRoundLinks();
      if (id === "body" || id === "drapeNedoWeightsFile") showReceivedBody();
    }
    const guidedKeys = guidedSourceStudies(id);
    const guidedProcessSource = guidedStudyMode() && ["cutOptions", "stockRequest", "stockPricing", "cutJobRequest",
      "sewOptions", "sewOptimize", "quotes", "market"].includes(id);
    invalidate([...keys, ...bodyDependentStudies(id), ...guidedKeys], guidedProcessSource || guidedKeys.length > 0 ||
      id === "treatmentRequest" ||
      (["preview", "accepted"].includes(studyBodyMode()) && ["drapeLegs", "drapeLegFraction", "drapeHipDeg", "drapeSkinning", "drapeHands", "drapeFeet", "drapeHandPose", "drapeThumbPose"].includes(id)) ||
      ["measurements", "fit", "body", "selfContact", "scenarioBody", "heatConditions", "vaporSurfaceConditions"].includes(id));
    return scenarioCasesLoading;
  });
}
for (const id of ["drapeLegFraction", "drapeHipDeg", "drapeThumbPose", "drapeNedoIterations", "drapeRhoInf", "maxSettleSteps", "elasticHoldSteps", "drapeElasticEa", "drapeSpacing", "timeMaxHalvings", "timeMaxTrials", "drapeStepS", "drapeSewSteps", "drapeDrapeSteps", "drapeNewtonTol", "staticTolMm", "staticMaxNewton", ...REALISM_NUM_SUFFIXES.map(suffix => "drape" + suffix)]) {
  $(id).addEventListener("input", () => {
    ++roundRead; roundToken = null; window.opener = null;
    invalidate(["fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies(id)], true);
  });
}
$("bodyFitFile").addEventListener("change", () => {
  ++roundRead; roundToken = null; window.opener = null; roundFiles.delete("bodyFitFile");
  showReceivedBody();
  $("bodyFitConsent").checked = false;
  invalidate(["bodyCheck", "fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies("bodyFitFile")], true);
});
for (const id of ["bodyFitConsent", "bodyArmDeg"]) {
  $(id).addEventListener(id === "bodyArmDeg" ? "input" : "change", () => {
    ++roundRead; roundToken = null; window.opener = null;
    invalidate([...(id === "bodyFitConsent" ? ["bodyCheck"] : []), "fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies(id)], true);
  });
}
for (const id of ["drapeIndependentArms", "drapeArmLeft", "drapeArmRight"]) {
  for (const event of ["input", "change"]) $(id).addEventListener(event, () => {
    armPoseControls();
    ++roundRead; roundToken = null; window.opener = null;
    invalidate(["fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies(id)], true);
  });
}
$("clearBodyFit").onclick = () => {
  ++roundRead; roundToken = null; window.opener = null;
  $("bodyFitFile").value = ""; roundFiles.delete("bodyFitFile"); $("bodyFitConsent").checked = false;
  showReceivedBody();
  invalidate(["bodyCheck", "fold", "heat", "vaporSurface", "coverage", ...bodyDependentStudies("bodyFitFile")], true);
};
$("studyOnBody").addEventListener("change", () => invalidate(["study"], true));
$("studyBodySource").addEventListener("change", () => invalidate(["scenario", ...(studyUsesBody() ? ["study"] : [])], true));
for (const [op, prefix] of [["thermalSteady", "steadyCheck"], ["thermalHistory", "historyCheck"]]) {
  $(prefix + "Quantity").addEventListener("change", () => {
    const quantity = $(prefix + "Quantity").value;
    const temperature = quantity === "cell_centre_temperature";
    if (op === "thermalHistory") {
      $("historyCheckCellField").hidden = $("historyCheckTemperature").hidden = !temperature;
      $("historyCheckPower").hidden = temperature;
      $("historyCheckMean").hidden = !historyMeter(quantity)?.mean;
    }
    for (const key of ["Limit", "Width"]) {
      $(prefix + key + "Unit").textContent = couponUnit(quantity);
      $(prefix + key).value = "";
    }
    if ($(prefix + "Enabled").checked) invalidate([op], true);
  });
  const inputs = ["Enabled", "Specimen", "Method", "Count", "Limit", "Width"];
  if (op === "thermalHistory") inputs.push("Cell", "Steps");
  for (const name of inputs) $(prefix + name).addEventListener(name === "Enabled" ? "change" : "input", () => {
    if (name === "Enabled" || $(prefix + "Enabled").checked) invalidate([op], true);
  });
}
$("steadyAdd").onclick = () => addSteadyLayer();
$("steadyReverse").onclick = () => {
  const layers = activeSteadyLayers();
  if (pending || !layers || layers.length < 2) return;
  // Contact i precedes layer i. On reversal it follows that same layer.
  const reversed = layers.slice().reverse().map(({ selection }, i) => {
    const next = steadyRow(JSON.parse(selection), selection, i);
    if (i) next.contact.value = layers[layers.length - i].contact.value;
    return next;
  });
  layers.splice(0, layers.length, ...reversed);
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
};
$("steadyUndo").onclick = () => {
  activeSteadyLayers()?.pop();
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
};
$("steadyEdit").onclick = () => {
  if (pending || !comparisonLayers) return;
  $("steadySource").value = "comparison";
  $("steadyConsent").checked = false;
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
};
$("steadyReset").onclick = () => {
  if (pending || steadySource() !== "comparison") return;
  comparisonLayers = copyReferenceLayers();
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
};
$("steadySource").addEventListener("change", () => {
  $("steadyConsent").checked = false;
  showSteadyLayers();
  invalidate(["thermalSteady"], true);
});
$("steadyRequest").addEventListener("change", () => {
  if (steadySource() === "file") invalidate(["thermalSteady"], true);
});
$("steadyConsent").addEventListener("change", () => invalidate(["thermalSteady"], true));
const steadyExampleFields = { Area: "0.01", Inside: "60", Outside: "20", InsideFilm: "0.01", OutsideFilm: "0.02" };
for (const key of Object.keys(steadyExampleFields)) {
  $("steady" + key).addEventListener("input", () => {
    if (!["file", "comparison"].includes(steadySource())) invalidate(["thermalSteady"], true);
  });
}
$("steadyFill").onclick = () => {
  const fields = steadySource() === "nist" ?
    { Area: "1", Inside: "35", Outside: "20", InsideFilm: "0.1", OutsideFilm: "0.1" } : steadyExampleFields;
  for (const [key, value] of Object.entries(fields)) $("steady" + key).value = value;
  invalidate(["thermalSteady"], true);
};
$("thermalPointTemperature").addEventListener("input", () => invalidate(["thermalPoint"], true));
for (const id of ["thermalFromPoint", "thermalFromSteady", "thermalFromReverse", "thermalFromFile", "thermalRefine"]) {
  $(id).addEventListener("change", () => invalidate(["thermalHistory"], true));
}
$("thermalRequest").addEventListener("change", () => {
  if (!$("thermalFileForm").hidden) invalidate(["thermalHistory"], true);
});
$("stackInitial").addEventListener("input", () => {
  if ($("thermalFromSteady").checked) invalidate(["thermalHistory"], true);
});
for (const id of ["layerCells", "layerStep", "layerSteps", "layerRecord"]) {
  $(id).addEventListener("input", () => {
    if ($("thermalFromPoint").checked || $("thermalFromSteady").checked) invalidate(["thermalHistory"], true);
  });
}
for (const id of ["layerArea", "layerInside", "layerOutside", "layerInsideFilm", "layerOutsideFilm"]) {
  $(id).addEventListener("input", () => {
    if ($("thermalFromPoint").checked) invalidate(["thermalHistory"], true);
  });
}
$("clearCoverageBridges").onclick = () => { $("coverageBridges").value = ""; invalidate(["coverage"]); };
$("coverageBridges").addEventListener("change", () => invalidate(["coverage"]));
function showReceivedBody() {
  clear(["roundBody"]); $("receivedBodyFiles").replaceChildren();
  const model = roundFiles.get("body"), fit = roundFiles.get("bodyFitFile"), weights = roundFiles.get("drapeNedoWeightsFile");
  $("receivedBodyNote").hidden = !model && !fit && !weights;
  $("receivedBodyNote").textContent = "Received sources remain local immutable snapshots. Manual file choices replace them. " +
    (fit ? "Review the original fit, confirm this wearer, and choose the exact model before draping. The transferred angle selects the ordinary drape pose." :
      model ? "The received model will be fitted to the current measurements when you choose Re-drape." :
      "Choose a body model before draping with the received NeDO weights.");
  if (model) link("roundBody", $("receivedBodyFiles"), { name: "body-model.ftxbody", bytes: model, mime: "application/octet-stream" });
  if (fit) link("roundBody", $("receivedBodyFiles"), { name: "body_fit.json", text: fit, mime: "application/json" });
  if (weights) link("roundBody", $("receivedBodyFiles"), { name: "nedo-weights.ftxnedo", bytes: weights, mime: "application/octet-stream" });
}
function clearImportFit() {
  if (selectedImportFit !== null && roundFiles.get("fit") === selectedImportFit) roundFiles.delete("fit");
  selectedImportFit = null;
  clear(["importFit"]); $("importFitFiles").replaceChildren(); $("importFitNote").hidden = true;
}
function clearSavedRoundLinks() {
  clear(["savedRoundFiles"]);
  $("savedRoundFiles").replaceChildren();
}
function clearRoundSources() {
  roundReader?.terminate(); roundReader = null;
  clearSavedRoundLinks();
  $("reviewRoundBody").hidden = false;
  cancelPhotoReturn();
  clearImportFit();
  ++roundRead; roundToken = null; roundFiles.clear(); window.opener = null;
  $("supplementalConsent").checked = false;
  $("bodyFitConsent").checked = false; showReceivedBody();
  $("roundImportNote").hidden = true;
}
$("clearRoundImport").onclick = () => { clearRoundSources(); resetPatternInput(); controls(); };
$("savedRound").onchange = () => {
  const files = Array.from($("savedRound").files);
  if (!files.length) return;
  $("savedRound").value = "";
  clearRoundSources();
  clearPhotoEvidence();
  for (const id of ["patternFile", "measurements", "fit", "body", "bodyFitFile", "supplementalFiles", "scenarioBody"]) $(id).value = "";
  const pattern = resetPatternInput(), revision = roundRead;
  $("roundImportNote").hidden = false;
  $("reviewRoundBody").hidden = true;
  $("roundImportText").textContent = "Reading the saved sources locally…";
  // The pattern worker can read source bytes before Wasm initialization. Never import a saved verdict.
  const finish = result => {
    if (roundReader !== reader) return;
    reader?.terminate(); roundReader = null;
    if (revision !== roundRead || pattern !== patternRead) {
      $("roundImportNote").hidden = true;
      return;
    }
    try {
      if (result.type !== "roundInputs") throw Error(result.message || "Unable to read the saved round.");
      if (result.model || result.bodyFit != null) {
        throw Error("This round used a fitted body. Reopen the ZIP with its original model in Pattern Workbench before choosing materials.");
      }
      installPattern(result.pattern, "Saved round pattern.json");
      roundFiles.set("patternFile", result.pattern);
      roundFiles.set("measurements", result.measurements);
      roundFiles.set("fit", result.fit);
      $("fitSource").value = "file";
      $("roundImportText").textContent = "Opened saved sources. Choose materials and bind to run fresh checks. Manual selections replace the saved inputs. Select a body separately for draping.";
      for (const [name, raw] of [["pattern.json", result.pattern], ["measurements.json", result.measurements], ["fit_spec.json", result.fit]]) {
        link("savedRoundFiles", $("savedRoundFiles"), { name, text:raw, mime:"application/json" });
      }
    } catch (e) {
      roundFiles.clear(); clearSavedRoundLinks(); resetPatternInput();
      $("roundImportText").textContent = "Could not open this round. " + e.message;
    }
    controls();
  };
  let reader = null;
  try {
    reader = roundReader = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    reader.onmessage = e => finish(e.data);
    reader.onerror = () => finish({message:"The local Pattern Workbench reader failed."});
    reader.postMessage({type:"openRound", files, request:revision});
  } catch (e) { finish(e); }
};
const roundOrigin = new URL(window.location.href).origin;
function offerCheckedGarment(op, msg, request) {
  const input = request.garmentInputs, effective = msg.evaluatedInputs, section = sections.get(op);
  if (!input || !effective || effective.pattern !== input.pattern || effective.fit !== input.fit ||
      typeof effective.measurements !== "string" || !/^[0-9a-f]{64}$/.test(input.sourceSha)) return;
  const context = { fit: new Blob([effective.fit], { type: "application/json" }),
    measurements: new Blob([effective.measurements], { type: "application/json" }),
    ...(op === "fold" ? { model: input.model, bodyFit: input.bodyFit === null ? null :
      new Blob([input.bodyFit], { type: "application/json" }), drapeSettings: input.drapeSettings,
      ...(input.nedoWeights ? { nedoWeights: input.nedoWeights } : {}) } : {}) };
  section.checkedGarment = context;
  const button = document.createElement("button"); button.type = "button"; button.textContent = "Continue checked garment in Pattern Workbench";
  button.onclick = () => {
    if (!ready || pending || section.checkedGarment !== context || !section.adoptions.includes(button)) return;
    openPatternWorkbench(input.pattern, input.sourceSha, context, op);
  };
  const note = document.createElement("p");
  note.textContent = "Continue with this evaluation's exact garment, fit targets and effective measurement evidence" +
    (op === "fold" ? ", plus its evaluated model, accepted body source when used, and drape settings." : ".") +
    " Review and check again in Pattern Workbench; no verdict or wearer consent is transferred.";
  section.adoptions.push(button); section.links.append(button); section.comparison.append(note);
}
function openPatternWorkbench(pattern, sourceSha, inputs = null, op = null) {
  if (patternTransfer && !patternTransfer.target.closed) {
    $("status").textContent = "A Pattern Workbench handoff is still opening. Finish or close that tab before opening another."; return;
  }
  const token = Array.from(crypto.getRandomValues(new Uint8Array(16)), v => v.toString(16).padStart(2,"0")).join("");
  const url = new URL("index.html", import.meta.url); url.searchParams.set("materialImport", token);
  const target = window.open(url.href, "_blank");
  if (!target) { $("status").textContent = "Pattern Workbench popup blocked. Download the source files and select them there instead."; return; }
  // The import is independent of the current binding. Never attach its wearer or material inputs.
  const payload = { pattern: new Blob([pattern], { type: "application/json" }), source_sha256: sourceSha };
  if (op === "garmentcode") payload.garmentcode = inputs;
  else if (inputs) payload.evaluatedInputs = inputs;
  patternTransfer = { target, token, op, payload };
  $("status").textContent = op === "garmentcode" ?
    "Opened the reviewed panels in Pattern Workbench. Choose body evidence there and run Draft and check. The materials study is unchanged." : inputs ?
    "Pattern Workbench opened with the checked garment's frozen inputs. Review its measurement evidence and confirm any accepted body for this wearer, then explicitly check again." :
    "Pattern Workbench opened. Select wearer and fit evidence there, then explicitly check before altering the pattern.";
}
$("openPatternWorkbench").onclick = () => {
  if (!ready || pending || !bound || typeof bound.pattern_json !== "string" || !/^[0-9a-f]{64}$/.test(bound.pattern_sha256)) return;
  openPatternWorkbench(bound.pattern_json, bound.pattern_sha256);
};
window.addEventListener("message", event => {
  const transfer = patternTransfer, m = event.data;
  if (!transfer || event.origin !== roundOrigin || event.source !== transfer.target ||
      m?.type !== "ftx-material-pattern-ready" || m.token !== transfer.token) return;
  transfer.target.postMessage(transfer.payload ? { type: "ftx-material-pattern", token: transfer.token, ...transfer.payload } :
    { type: "ftx-material-pattern-cancelled", token: transfer.token }, roundOrigin);
  patternTransfer = null;
});
const handoffType = traceImport ? "ftx-trace-pattern" : "ftx-round-sources";
if (roundToken && /^[0-9a-f]{32}$/.test(roundToken) && roundOrigin !== "null" && window.opener) {
  const sender = window.opener;
  $("roundImportNote").hidden = false;
  if (traceImport) $("clearRoundImport").textContent = "Clear received tracing pattern";
  $("roundImportText").textContent = traceImport ? "Waiting for the current tracing review. Material binding and every computation require your action." :
    "Waiting for the current flat round. Material binding and every computation require your action.";
  window.addEventListener("message", async event => {
    const m = event.data;
    if (!roundToken || event.origin !== roundOrigin || event.source !== sender || m?.token !== roundToken ||
      ![handoffType, `${handoffType}-cancelled`].includes(m.type)) return;
    roundToken = null; window.opener = null;
    const rev = ++roundRead;
    $("supplementalConsent").checked = false;
    resetPatternInput();
    try {
      if (m.type.endsWith("-cancelled")) throw Error("The source review changed before transfer. Review it again.");
      if (traceImport && (typeof m.source_sha256 !== "string" || !/^[0-9a-f]{64}$/.test(m.source_sha256))) {
        throw Error("A traced pattern needs its source image SHA-256.");
      }
      const settings = traceImport ? undefined : m.drapeSettings;
      if (settings !== undefined && (!settings || typeof settings !== "object" || Array.isArray(settings) ||
          ![0, 2].includes(settings.self_contact_mm) || typeof settings.two_start !== "boolean" ||
          !["standing", "seated", "squat"].includes(settings.legs) || !Number.isFinite(settings.leg_fraction) ||
          settings.leg_fraction < 0 || settings.leg_fraction > 1 ||
          (settings.hip_abduction_deg !== undefined && (!Number.isFinite(settings.hip_abduction_deg) || Math.abs(settings.hip_abduction_deg) > 180)) ||
          (settings.skinning !== undefined && !["lbs", "dqs"].includes(settings.skinning)) ||
          (settings.hand_collider !== undefined && !["convex", "wrist", "palm", "knuckle", "full"].includes(settings.hand_collider)) ||
          (settings.foot_collider !== undefined && !["convex", "ankle"].includes(settings.foot_collider)) ||
          (settings.hand_pose !== undefined && !["open", "tucked"].includes(settings.hand_pose)) ||
          !Number.isSafeInteger(settings.max_settle_steps) ||
          settings.max_settle_steps < 0 || settings.max_settle_steps > 256)) throw Error("Received drape settings are incomplete or outside the supported controls.");
      checkedTimeSubdivision(settings?.time_subdivision);
      const newton = checkedNewtonStrategy(settings?.newton_strategy);
      checkedIntegrator(settings?.integrator);
      const checkedSchedule = checkedDrapeSchedule(settings);
      checkedElasticHoldSteps(settings?.elastic_hold_steps, checkedSchedule?.drape_steps ?? 36);
      checkedElasticEa(settings?.elastic_ea_n);
      checkedSpacing(settings?.spacing_mm);
      checkedStaticEquilibrium(settings?.static_equilibrium);
      checkedThumbPose(settings?.thumb_pose);
      checkedArmPose(settings?.arm_pose);
      checkedRealismOptions(settings);
      const hasArm = settings !== undefined && Object.hasOwn(settings, "arm_abduction_deg");
      if (hasArm && (!Number.isFinite(settings.arm_abduction_deg) || settings.arm_abduction_deg < 0 || settings.arm_abduction_deg > 180)) {
        throw Error("Received drape arm angle must be from 0 to 180 degrees.");
      }
      const files = new Map();
      if (newton?.kind === "nedo") {
        if (!(m.nedoWeights instanceof Blob) || !m.nedoWeights.size || m.nedoWeights.size > 16 * 1024 * 1024) {
          throw Error("A NeDO handoff needs its original weights, nonempty and at most 16 MiB.");
        }
        const bytes = await m.nedoWeights.arrayBuffer();
        if (rev !== roundRead) return;
        if (!bytes.byteLength || bytes.byteLength > 16 * 1024 * 1024) throw Error("Received NeDO weights exceed their input budget.");
        files.set("drapeNedoWeightsFile", new Blob([bytes]));
      } else if (m.nedoWeights !== undefined) throw Error("A handoff without NeDO cannot contain unused weights.");
      const inputs = traceImport ? [["pattern", "patternFile"]] : [["pattern", "patternFile"], ["measurements", "measurements"], ["fit", "fit"]];
      for (const [key, id] of inputs) {
        const blob = traceImport ? m.pattern : m.files?.[key];
        if (!(blob instanceof Blob) || blob.size > 64 * 1024 * 1024) throw Error("Each transferred file must be JSON within 64 MiB.");
        const bytes = await blob.arrayBuffer();
        if (rev !== roundRead) return;
        if (bytes.byteLength > 64 * 1024 * 1024) throw Error("A round file exceeds 64 MiB.");
        const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
        const parsed = JSON.parse(raw);
        if (traceImport && parsed?.meta?.scale_status !== "FITTED") throw Error("Fit and review the trace scale before choosing materials; use Pattern Workbench for an unscaled trace.");
        files.set(id, raw);
      }
      const context = traceImport ? undefined : m.bodySource;
      if (context != null) {
        if (typeof context !== "object" || Array.isArray(context) || (!context.model && !context.fit)) throw Error("Body context needs a model or an accepted-fit source.");
        if (context.model != null) {
          if (!(context.model instanceof Blob) || !context.model.size || context.model.size > 256 * 1024 * 1024) throw Error("Received body model must be a nonempty file within 256 MiB.");
          files.set("body", context.model);
        }
        if (context.fit != null) {
          if (!(context.fit instanceof Blob) || context.fit.size > 16 * 1024 * 1024) throw Error("Received accepted fit exceeds its 16 MiB input budget.");
          if (!Number.isFinite(context.armDeg) || context.armDeg < 0 || context.armDeg > 180) throw Error("Received drape arm angle must be from 0 to 180 degrees.");
          if (hasArm && settings.arm_abduction_deg !== context.armDeg) throw Error("Received drape arm angles disagree.");
          const bytes = await context.fit.arrayBuffer();
          if (rev !== roundRead) return;
          if (bytes.byteLength > 16 * 1024 * 1024) throw Error("Received accepted fit exceeds its 16 MiB input budget.");
          const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
          const parsed = JSON.parse(raw);
          if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw Error("Received accepted fit must be a JSON object.");
          files.set("bodyFitFile", raw);
        } else if (context.armDeg != null) throw Error("A received drape pose requires an accepted-fit source.");
      }
      installPattern(files.get("patternFile"), traceImport ? `Traced pattern.json — image ${m.source_sha256}` : "Received round pattern.json");
      for (const [id, raw] of files) roundFiles.set(id, raw);
      if (files.has("drapeNedoWeightsFile")) $("drapeNedoWeightsFile").value = "";
      if (files.has("fit")) $("fitSource").value = "file";
      $("bodyArmDeg").value = String(hasArm ? settings.arm_abduction_deg : context?.fit ? context.armDeg : 35);
      setArmPose(settings?.arm_pose);
      if (settings !== undefined) {
        $("selfContact").checked = settings.self_contact_mm === 2; $("twoStart").checked = settings.two_start;
        $("drapeLegs").value = settings.legs; $("drapeLegFraction").value = String(settings.leg_fraction);
        $("drapeHipDeg").value = String(settings.hip_abduction_deg ?? 0);
        $("drapeSkinning").value = settings.skinning ?? "lbs";
        $("drapeHands").value = settings.hand_collider ?? "convex";
        if ($("drapeFeet")) $("drapeFeet").value = settings.foot_collider ?? "convex";
        if ($("drapeHandPose")) $("drapeHandPose").value = settings.hand_pose ?? "open";
        $("maxSettleSteps").value = String(settings.max_settle_steps);
        setTimeSubdivision(settings.time_subdivision);
        setNewtonStrategy(settings.newton_strategy);
        setIntegrator(settings.integrator);
        setDrapeSchedule(settings);
        setElasticHoldSteps(settings.elastic_hold_steps, settings.drape_steps ?? 36);
        setElasticEa(settings.elastic_ea_n);
        setSpacing(settings.spacing_mm);
        setStaticEquilibrium(settings.static_equilibrium);
        setThumbPose(settings.thumb_pose);
        setRealismOptions(settings);
      }
      $("supplementalConsent").checked = false;
      $("bodyFitConsent").checked = false; showReceivedBody();
      $("roundImportText").textContent = traceImport ?
        `Received traced pattern.json for image ${m.source_sha256}. Exact source retained. Assign materials, then Freeze selections and bind before running a consumer. Select measurements, fit and body evidence separately. Tracing remains REVIEW_ONLY; unscaled geometry is not ready for cutting. Manual file choices replace received inputs.` :
        "Received pattern.json, measurements.json and fit_spec.json. Originals retained in this tab. Review sources, then Freeze selections and bind before running a consumer. " +
        (context ? "Selected body sources also arrived; review them and confirm the accepted-fit association separately before draping. " : "Choose a body separately for draping. ") +
        (settings !== undefined ? "Drape controls retain the source round's posture, settling, contact and sewing-path choices. " : "") +
        (files.has("drapeNedoWeightsFile") ? "The exact NeDO weights also arrived and will be validated by the local solver when used. " : "") +
        "Manual file choices replace received inputs.";
      controls();
    } catch (e) {
      if (rev !== roundRead) return;
      roundFiles.clear(); showReceivedBody(); resetPatternInput();
      $("roundImportText").textContent = `${traceImport ? "Tracing" : "Round"} handoff refused: ${e.message || e} Choose the files manually or return to the current review.`;
      controls();
    }
  });
  sender.postMessage({ type: `${handoffType}-ready`, token: roundToken }, roundOrigin);
} else roundToken = null;
window.addEventListener("pagehide", () => { clearPhotoEvidence(); clearRoundSources(); resetGuidedFit(); ++savedStudyRead;
  retainHistory(null);
  clearBenchPhotoReturn();
  pending = null; ++epoch; worker?.terminate(); clear(["bind", ...operations, "studySave", "savedStudy", "benchObservationSource", "benchObservationSave", "rollOptionsDraft", "stagedInterfaces"]); });
start();
