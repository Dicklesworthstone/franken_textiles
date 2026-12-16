// Local browser controller for web/knit.html (FTX-K18).
import { BODY_KNIT_FIELDS, buildBodyKnitInput } from "./knit-body-design.js";
const statusEl = document.getElementById("knitStatus");
const errorEl = document.getElementById("error");
const runSwatchBtn = document.getElementById("runSwatch");
const useSwatchForDyeBtn = document.getElementById("useSwatchForDyeBtn");
const createSwatchRecordBtn = document.getElementById("createSwatchRecord");
const useGeneratedSwatchTemplateBtn = document.getElementById("useGeneratedSwatchTemplate");
const useSwatchRecordForExportBtn = document.getElementById("useSwatchRecordForExport");
const clearExportQualificationHandoffBtn = document.getElementById("clearExportQualificationHandoff");
const runPanelBtn = document.getElementById("runPanel");
const usePanelForExportBtn = document.getElementById("usePanelForExportBtn");
const usePanelForDrapeBtn = document.getElementById("usePanelForDrapeBtn");
const usePanelForDyeBtn = document.getElementById("usePanelForDyeBtn");
const usePanelForInspectBtn = document.getElementById("usePanelForInspectBtn");
const runOutlineBtn = document.getElementById("runOutline");
const cancelOutlineBtn = document.getElementById("cancelOutline");
const useOutlineForExportBtn = document.getElementById("useOutlineForExportBtn");
const useOutlineForDrapeBtn = document.getElementById("useOutlineForDrapeBtn");
const useOutlineForDyeBtn = document.getElementById("useOutlineForDyeBtn");
const useOutlineForInspectBtn = document.getElementById("useOutlineForInspectBtn");
const runPulloverBtn = document.getElementById("runPullover");
const cancelPulloverBtn = document.getElementById("cancelPullover");
const runExportBtn = document.getElementById("runExport");
const cancelExportBtn = document.getElementById("cancelExport");
const clearExportPatternHandoffBtn = document.getElementById("clearExportPatternHandoff");
const clearExportDrapeReceiptHandoffBtn = document.getElementById("clearExportDrapeReceiptHandoff");
const useExportedForDrapeBtn = document.getElementById("useExportedForDrapeBtn");
const useExportedForDyeBtn = document.getElementById("useExportedForDyeBtn");
const useExportedForInspectBtn = document.getElementById("useExportedForInspectBtn");
const clearDrapePatternHandoffBtn = document.getElementById("clearDrapePatternHandoff");
const runSurfaceBtn = document.getElementById("runSurface");
const runDrapeBtn = document.getElementById("runDrape");
const cancelDrapeBtn = document.getElementById("cancelDrape");
const useDrapedForDyeBtn = document.getElementById("useDrapedForDyeBtn");
const useDrapedForExportBtn = document.getElementById("useDrapedForExportBtn");
const runDyeBtn = document.getElementById("runDye");
const cancelDyeBtn = document.getElementById("cancelDye");
const clearDyePatternHandoffBtn = document.getElementById("clearDyePatternHandoff");
const useOptimizedDyeBtn = document.getElementById("useOptimizedDyeBtn");
const runDyeExportBtn = document.getElementById("runDyeExport");
const cancelDyeExportBtn = document.getElementById("cancelDyeExport");
const clearDyeExportHandoffBtn = document.getElementById("clearDyeExportHandoff");
const runShellBtn = document.getElementById("runShell");
const cancelShellBtn = document.getElementById("cancelShell");
const useExtractedShellBtn = document.getElementById("useExtractedShellBtn");
const clearShellHandoffBtn = document.getElementById("clearShellHandoff");
const runInspectBtn = document.getElementById("runInspect");
const cancelInspectBtn = document.getElementById("cancelInspect");
const clearInspectPatternHandoffBtn = document.getElementById("clearInspectPatternHandoff");

let worker = null;
let engineReady = false;
let reqId = 0;
const latestRequestByKind = { swatch: 0, panel: 0, outline: 0, pullover: 0, export: 0, surface: 0, drape: 0, nedoWeights: 0, dye: 0, dye_export: 0, shell: 0, inspect: 0 };
let nedoWeightsRequest = 0;
let nedoWeightsSummary = null;
const MAX_NEDO_WEIGHTS_BYTES = 16 * 1024 * 1024;
const pendingOutlineRequests = new Set();
const pendingPulloverRequests = new Set();
const pendingExportRequests = new Set();
const pendingSurfaceRequests = new Set();
const pendingDrapeRequests = new Set();
const pendingDyeRequests = new Set();
const pendingDyeExportRequests = new Set();
const pendingShellRequests = new Set();
const pendingInspectRequests = new Set();
const targetByRequest = new Map();
const swatchContextByRequest = new Map();
const panelContextByRequest = new Map();
const outlineContextByRequest = new Map();
const exportPatternByRequest = new Map();
const drapePatternByRequest = new Map();
const downloadUrlsByContainer = new WeakMap();
const MAX_OUTLINE_INPUT_BYTES = 1024 * 1024;
const MAX_EXPORT_INPUT_BYTES = 4 * 1024 * 1024;
const MAX_TARGET_IMAGE_BYTES = 2 * 1024 * 1024;
const MAX_SHELL_INPUT_BYTES = 16 * 1024 * 1024;
const MAX_DRAFT_INPUT_BYTES = 24 * 1024 * 1024;
const MAX_DRAPE_INPUT_BYTES = 32 * 1024 * 1024;
const MAX_ANNY_MODEL_BYTES = 512 * 1024 * 1024;
const DEFAULT_ADAPTIVE_BARRIER = Object.freeze({
  target_gap_fraction: 0.5,
  min_gap_fraction: 0.05,
  growth_factor: 2.0,
  membrane_floor_scale: 1e-5,
  kappa_min: 1e-3,
  kappa_max: 1e5,
});
const DEFAULT_AIR_DRAG = Object.freeze({
  rho_air_kg_m3: 1.225,
  c_normal: 1.2,
  c_tangent: 0.05,
  eps_v_m_s: 1e-3,
});
let surfaceMesh = null;
let drapeMesh = null;
let latestSwatchKnit = null;
let latestSwatchTemplate = null;
let latestGeneratedSwatchTemplate = null;
let latestSwatchRecord = null;
let handedOffSwatchQualification = null;
let swatchTemplateRevision = 0;
const SWATCH_RECORD_INPUT_IDS = [
  "swatchRecordId", "swatchRecordLot", "swatchRecordWales", "swatchRecordCourses",
  "swatchRecordThickness", "swatchRecordCam", "swatchRecordDate", "swatchRecordReference",
  "swatchRecordMethod", "swatchRecordConditioning", "swatchRecordNote", "swatchRecordWashed",
];
let latestPanelKnit = null;
let latestOutlineKnit = null;
let handedOffExportPattern = null;
let latestExportedKnit = null;
let handedOffDrapePattern = null;
let latestDrapedKnit = null;
let handedOffDyePattern = null;
let handedOffInspectPattern = null;
let latestExtractedShell = null;
let handedOffShell = null;
let latestOptimizedDye = null;
let handedOffDye = null;

const PANEL_MACHINE_DEFAULTS = {
  "kniterate-7e": { needle_pitch_mm: 25.4 / 7.0, wales_per_100mm: 16.5, courses_per_100mm: 22.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 7.0, yarn_tex: 200.0 },
  "brother-kh930-ayab": { needle_pitch_mm: 4.5, wales_per_100mm: 13.5, courses_per_100mm: 18.0, carrier_id: "A", secondary_carrier_id: "B", cam_setting: 7.0, yarn_tex: 150.0 },
  "brother-kh270-ayab": { needle_pitch_mm: 9.0, wales_per_100mm: 6.5, courses_per_100mm: 9.0, carrier_id: "A", secondary_carrier_id: "B", cam_setting: 6.0, yarn_tex: 400.0 },
  "generic-vbed-12e": { needle_pitch_mm: 25.4 / 12.0, wales_per_100mm: 28.5, courses_per_100mm: 38.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 45.0, yarn_tex: 80.0 },
  "generic-slider-12e": { needle_pitch_mm: 25.4 / 12.0, wales_per_100mm: 28.5, courses_per_100mm: 38.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 45.0, yarn_tex: 80.0 },
  "hand-knit": { needle_pitch_mm: 4.0, wales_per_100mm: 15.0, courses_per_100mm: 20.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 7.0, yarn_tex: 180.0 },
  "shima-seiki-12e-handoff": { needle_pitch_mm: 25.4 / 12.0, wales_per_100mm: 28.5, courses_per_100mm: 38.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 45.0, yarn_tex: 80.0 },
  "stoll-12e-handoff": { needle_pitch_mm: 25.4 / 12.0, wales_per_100mm: 28.5, courses_per_100mm: 38.0, carrier_id: "1", secondary_carrier_id: "2", cam_setting: 11.0, yarn_tex: 80.0 },
};

function showError(msg) {
  errorEl.textContent = msg;
  errorEl.hidden = false;
}

function clearError() {
  errorEl.textContent = "";
  errorEl.hidden = true;
}

function clearDownloads(container) {
  const urls = downloadUrlsByContainer.get(container);
  if (urls) {
    for (const url of urls) URL.revokeObjectURL(url);
  }
  downloadUrlsByContainer.set(container, []);
  container.textContent = "";
}

function makeDownload(container, filename, data, mime = "text/plain") {
  const url = URL.createObjectURL(new Blob([data], { type: mime }));
  const urls = downloadUrlsByContainer.get(container) || [];
  urls.push(url);
  downloadUrlsByContainer.set(container, urls);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.textContent = `Download ${filename}`;
  container.append(a);
}

function decodeBase64Bytes(b64) {
  const binary = atob(String(b64));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function encodeBytesBase64(bytes) {
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    let chunk = "";
    for (let j = 0; j < slice.length; j++) chunk += String.fromCharCode(slice[j]);
    binary += chunk;
  }
  return btoa(binary);
}

function clearPulloverResult() {
  cancelPulloverBtn.disabled = pendingPulloverRequests.size === 0;
  clearDownloads(document.getElementById("pulloverDownloads"));
  document.getElementById("pulloverOut").hidden = true;
  document.getElementById("pulloverSummary").textContent = "";
  document.getElementById("pulloverPre").textContent = "";
}

function invalidatePullover() {
  latestRequestByKind.pullover = ++reqId;
  clearPulloverResult();
}

function clearInspectResult() {
  cancelInspectBtn.disabled = pendingInspectRequests.size === 0;
  clearDownloads(document.getElementById("inspectDownloads"));
  document.getElementById("inspectOut").hidden = true;
  for (const id of ["inspectSummary", "inspectDimensionNote", "inspectYarnSummary", "inspectMachineRows", "inspectYarnRows", "inspectPre"]) {
    document.getElementById(id).textContent = "";
  }
}

function invalidateInspect() {
  latestRequestByKind.inspect = ++reqId;
  clearInspectResult();
}

function updateInspectPatternHandoffUi() {
  const box = document.getElementById("inspectPatternHandoff");
  const text = document.getElementById("inspectPatternHandoffText");
  if (handedOffInspectPattern) {
    const shaSuffix = handedOffInspectPattern.pattern_sha256
      ? ` (SHA-256 ${handedOffInspectPattern.pattern_sha256.slice(0, 12)}…)`
      : "";
    const origin = handedOffInspectPattern.source_section || "Section 2";
    text.textContent = `Using ${handedOffInspectPattern.pattern_name || "pattern.knit.json"} from ${origin}${shaSuffix}. Choose a local Pattern JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
}

function clearInspectPatternHandoff() {
  const hadHandoff = handedOffInspectPattern !== null;
  handedOffInspectPattern = null;
  updateInspectPatternHandoffUi();
  return hadHandoff;
}

function handoffPatternToInspect(candidate, sectionLabel) {
  clearError();
  if (!candidate) {
    showError(`Draft or verify a knit pattern in ${sectionLabel} first before sending it to Section 9 inspection.`);
    return;
  }
  handedOffInspectPattern = { ...candidate, source_section: sectionLabel };
  document.getElementById("inspectPattern").value = "";
  invalidateInspect();
  updateInspectPatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffInspectPattern.pattern_name} from ${sectionLabel} into Section 9 Inspect. Click Inspect Pattern to compare all built-in machine profiles and yarn requirements.`;
}

function updateExportPatternHandoffUi() {
  const box = document.getElementById("exportPatternHandoff");
  const text = document.getElementById("exportPatternHandoffText");
  const isSaved = (document.getElementById("exportKind").value || "saved") === "saved";
  if (handedOffExportPattern && isSaved) {
    const shaSuffix = handedOffExportPattern.pattern_sha256
      ? ` (SHA-256 ${handedOffExportPattern.pattern_sha256.slice(0, 12)}…)`
      : "";
    const origin = handedOffExportPattern.source_section || "Section 2";
    text.textContent = `Using ${handedOffExportPattern.pattern_name || "panel.knit.json"} from ${origin}${shaSuffix}. Choose a local Pattern JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
  updateExportDrapeReceiptHandoffUi();
}

function usesDrapedExportPattern() {
  return (document.getElementById("exportKind").value || "saved") === "saved" &&
    !document.getElementById("exportPattern").files[0] &&
    handedOffExportPattern?.source_section === "Section 5";
}

function updateExportDrapeReceiptHandoffUi() {
  const active = usesDrapedExportPattern() && Boolean(handedOffExportPattern.receipt_json);
  document.getElementById("exportDrapeReceiptHandoff").hidden = !active;
  document.getElementById("exportDrapeReceiptHandoffText").textContent = active
    ? (document.getElementById("exportDrapeReceipt").files[0]
      ? "Your local Drape Receipt JSON overrides the returned Section 5 receipt. Native checks will verify it against the selected pattern and material."
      : "Using the original sealed drape receipt with its exact Section 5 pattern. Choose the machine, measured swatch qualification and source material independently, then verify again. Physical knitting and wearer fit remain unqualified.")
    : "";
}

function clearExportPatternHandoff() {
  const hadHandoff = handedOffExportPattern !== null;
  handedOffExportPattern = null;
  updateExportPatternHandoffUi();
  return hadHandoff;
}

function updateDrapePatternHandoffUi() {
  const box = document.getElementById("drapePatternHandoff");
  const text = document.getElementById("drapePatternHandoffText");
  if (handedOffDrapePattern) {
    const shaSuffix = handedOffDrapePattern.pattern_sha256
      ? ` (SHA-256 ${handedOffDrapePattern.pattern_sha256.slice(0, 12)}…)`
      : "";
    const origin = handedOffDrapePattern.source_section || "Section 4";
    text.textContent = `Using ${handedOffDrapePattern.pattern_name || "pattern.knit.json"} from ${origin}${shaSuffix}. Choose a local Knit Pattern JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
}

function clearDrapePatternHandoff() {
  const hadHandoff = handedOffDrapePattern !== null;
  handedOffDrapePattern = null;
  updateDrapePatternHandoffUi();
  return hadHandoff;
}

function clearExportResult() {
  cancelExportBtn.disabled = pendingExportRequests.size === 0;
  latestExportedKnit = null;
  useExportedForDrapeBtn.disabled = true;
  useExportedForDyeBtn.disabled = true;
  useExportedForInspectBtn.disabled = true;
  clearDownloads(document.getElementById("exportDownloads"));
  document.getElementById("exportOut").hidden = true;
  document.getElementById("exportSummary").textContent = "";
  document.getElementById("exportBodyEvidence").hidden = true;
  document.getElementById("exportBodyBasis").textContent = "";
  document.getElementById("exportReadiness").replaceChildren();
  document.getElementById("exportComparisons").open = false;
  document.getElementById("exportComparisonRows").replaceChildren();
  document.getElementById("exportPre").textContent = "";
}

function invalidateExport({ preserveDrapeInput = false } = {}) {
  latestRequestByKind.export = ++reqId;
  exportPatternByRequest.clear();
  clearExportResult();
  if (!preserveDrapeInput && handedOffDrapePattern?.source_section === "Section 4" && clearDrapePatternHandoff()) {
    invalidateSurface();
    invalidateDrape();
  }
  if (handedOffDyePattern?.source_section === "Section 4" && clearDyePatternHandoff()) {
    invalidateDye();
    selectDyeMode();
  }
  if (handedOffInspectPattern?.source_section === "Section 4" && clearInspectPatternHandoff()) {
    invalidateInspect();
  }
}

function updateDyePatternHandoffUi() {
  const box = document.getElementById("dyePatternHandoff");
  const text = document.getElementById("dyePatternHandoffText");
  if (handedOffDyePattern) {
    const parts = [handedOffDyePattern.pattern_name || "pattern.knit.json"];
    if (handedOffDyePattern.receipt_json) parts.push("sealed knit_drape_receipt.json");
    if (handedOffDyePattern.knitout_text) parts.push("swatch.k (Knitout v2 for Regime 3)");
    const shaSuffix = handedOffDyePattern.pattern_sha256
      ? ` (SHA-256 ${handedOffDyePattern.pattern_sha256.slice(0, 12)}…)`
      : "";
    const origin = handedOffDyePattern.source_section || "Section 5";
    text.textContent = `Using ${parts.join(" + ")} from ${origin}${shaSuffix}. Choose a local Knit Pattern JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
}

function clearDyePatternHandoff() {
  const hadHandoff = handedOffDyePattern !== null;
  handedOffDyePattern = null;
  updateDyePatternHandoffUi();
  return hadHandoff;
}

function syncCancelDrapeBtn() {
  cancelDrapeBtn.disabled = pendingDrapeRequests.size === 0 && pendingSurfaceRequests.size === 0;
}

function clearSurfaceResult() {
  syncCancelDrapeBtn();
  surfaceMesh = null;
  clearDownloads(document.getElementById("surfaceDownloads"));
  document.getElementById("surfaceOut").hidden = true;
  document.getElementById("surfaceSummary").textContent = "";
  document.getElementById("surfaceLegend").textContent = "";
  document.getElementById("surfacePre").textContent = "";
}

function invalidateSurface() {
  latestRequestByKind.surface = ++reqId;
  clearSurfaceResult();
}

function clearDrapeResult() {
  syncCancelDrapeBtn();
  drapeMesh = null;
  latestDrapedKnit = null;
  useDrapedForDyeBtn.disabled = true;
  useDrapedForExportBtn.disabled = true;
  clearDownloads(document.getElementById("drapeDownloads"));
  document.getElementById("drapeOut").hidden = true;
  document.getElementById("drapeSummary").textContent = "";
  document.getElementById("drapePre").textContent = "";
  document.getElementById("drapeFrameLabel").textContent = "";
}

function invalidateDrape() {
  latestRequestByKind.drape = ++reqId;
  drapePatternByRequest.clear();
  clearDrapeResult();
  if (handedOffExportPattern?.source_section === "Section 5" && clearExportPatternHandoff()) {
    // A changed drape retires its return, while its original pattern remains an input
    // for the next solve. Invalidating that input would create a Section 4/5 cycle.
    invalidateExport({ preserveDrapeInput: true });
  }
  if (handedOffDyePattern?.source_section === "Section 5" && clearDyePatternHandoff()) {
    invalidateDye();
    selectDyeMode();
  }
}

function updateExportQualificationHandoffUi() {
  const box = document.getElementById("exportQualificationHandoff");
  box.hidden = handedOffSwatchQualification === null;
  document.getElementById("exportQualificationHandoffText").textContent = handedOffSwatchQualification
    ? `Using authored swatch record ${handedOffSwatchQualification.id} from Section 1. Choose the matching machine and independently selected source material digest. Native garment checks have not yet run. Select a local qualification file to replace this record.`
    : "";
}

function clearExportQualificationHandoff() {
  const hadHandoff = handedOffSwatchQualification !== null;
  handedOffSwatchQualification = null;
  updateExportQualificationHandoffUi();
  return hadHandoff;
}

function invalidateSwatchRecord() {
  swatchTemplateRevision += 1;
  latestSwatchRecord = null;
  useSwatchRecordForExportBtn.disabled = true;
  clearDownloads(document.getElementById("swatchRecordDownloads"));
  document.getElementById("swatchRecordStatus").textContent = "";
  document.getElementById("swatchRecordPre").textContent = "";
  if (clearExportQualificationHandoff()) {
    invalidateExport();
    selectExportMode();
  }
}

function resetSwatchRecordSource() {
  invalidateSwatchRecord();
  latestSwatchTemplate = null;
  createSwatchRecordBtn.disabled = true;
  document.getElementById("swatchRecordFields").disabled = true;
  for (const id of SWATCH_RECORD_INPUT_IDS) {
    const input = document.getElementById(id);
    input.value = "";
    input.checked = false;
    input.disabled = true;
  }
  document.getElementById("swatchRecordSource").textContent =
    "Generate a kit with an exact source material digest, or import a saved template.";
}

function swatchTemplateSource(template, label, machine = null, camSettings = null, origin = "imported") {
  if (!template || typeof template !== "object" || Array.isArray(template) ||
      typeof template.machine_sha256 !== "string" || typeof template.material_sha256 !== "string" ||
      !/^[a-fA-F0-9]{64}$/.test(template.machine_sha256 || "") ||
      !/^[a-fA-F0-9]{64}$/.test(template.material_sha256 || "")) {
    throw new Error("Swatch recording requires the template's exact 64-character machine and material SHA-256 identities. A placeholder material cannot be recorded as measured.");
  }
  // Templates supply identities only; their numbers, dates and protocols are not observations.
  return Object.freeze({
    machine_sha256: template.machine_sha256,
    material_sha256: template.material_sha256,
    label, machine, origin,
    cam_settings: camSettings ? Object.freeze([...camSettings]) : null,
  });
}

function adoptSwatchTemplate(source) {
  latestSwatchTemplate = source;
  createSwatchRecordBtn.disabled = false;
  document.getElementById("swatchRecordFields").disabled = false;
  for (const id of SWATCH_RECORD_INPUT_IDS) document.getElementById(id).disabled = false;
  document.getElementById("swatchRecordSource").textContent =
    `${source.label} · machine SHA-256 ${source.machine_sha256} · material SHA-256 ${source.material_sha256}` +
    (source.cam_settings ? ` · generated cam zones: ${source.cam_settings.join(", ")}` : " · imported source identities await native checks") +
    ". All measurements and observation metadata must be entered independently.";
}

function authoredSwatchRecord() {
  if (!latestSwatchTemplate) throw new Error("Generate or import a swatch template with exact machine and material identities first.");
  const requiredText = (id, label) => {
    const value = document.getElementById(id).value.trim();
    if (!value) throw new Error(`${label} is required.`);
    return value;
  };
  const positive = (id, label) => {
    const value = parseFiniteInput(id, label);
    if (value <= 0) throw new Error(`${label} must be positive.`);
    return value;
  };
  if (!document.getElementById("swatchRecordWashed").checked) {
    throw new Error("Confirm that these are actual measurements of the washed and blocked swatch.");
  }
  const lot = requiredText("swatchRecordLot", "Yarn Lot / Batch");
  const reference = requiredText("swatchRecordReference", "Observation Reference");
  if (lot === "FILL_IN_YARN_LOT_ID" || reference === "local:unmeasured_template") {
    throw new Error("Replace the template's yarn-lot and observation-source placeholders with your actual observation.");
  }
  const date = requiredText("swatchRecordDate", "Observation Date");
  const parsedDate = new Date(`${date}T00:00:00Z`);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date) || !Number.isFinite(parsedDate.getTime()) ||
      parsedDate.toISOString().slice(0, 10) !== date) {
    throw new Error("Observation Date must be a real calendar date in YYYY-MM-DD form.");
  }
  const cam = parseFiniteInput("swatchRecordCam", "Cam Setting of Measured Zone");
  if (latestSwatchTemplate.cam_settings && !latestSwatchTemplate.cam_settings.includes(cam)) {
    throw new Error("The measured cam setting must identify one of this kit's generated cam zones.");
  }
  const conditioning = document.getElementById("swatchRecordConditioning").value.trim();
  return {
    id: requiredText("swatchRecordId", "Observation ID"),
    material_sha256: latestSwatchTemplate.material_sha256,
    machine_sha256: latestSwatchTemplate.machine_sha256,
    yarn_lot_id: lot,
    was_washed_and_blocked: true,
    wales_per_100mm: positive("swatchRecordWales", "Measured Wales per 100 mm"),
    courses_per_100mm: positive("swatchRecordCourses", "Measured Courses per 100 mm"),
    thickness_mm: positive("swatchRecordThickness", "Measured Relaxed Thickness"),
    cam_stitch_setting: cam,
    evidence: "measured",
    source: { reference, accessed_on: date, note: document.getElementById("swatchRecordNote").value.trim() },
    method: requiredText("swatchRecordMethod", "Measurement and Wash / Block Method"),
    conditioning: conditioning ? { operator_notes: conditioning } : {},
    allow_estimates: false,
  };
}

function clearSwatchResult() {
  latestGeneratedSwatchTemplate = null;
  useGeneratedSwatchTemplateBtn.disabled = true;
  if (latestSwatchTemplate?.origin === "imported") swatchTemplateRevision += 1;
  else resetSwatchRecordSource();
  latestSwatchKnit = null;
  useSwatchForDyeBtn.disabled = true;
  clearDownloads(document.getElementById("swatchDownloads"));
  document.getElementById("swatchSvgBox").replaceChildren();
  document.getElementById("swatchPre").textContent = "";
  document.getElementById("swatchOut").hidden = true;
}

function invalidateSwatch() {
  latestRequestByKind.swatch = ++reqId;
  swatchContextByRequest.clear();
  clearSwatchResult();
  if (handedOffDyePattern?.source_section === "Section 1" && clearDyePatternHandoff()) {
    invalidateDye();
    selectDyeMode();
  }
}

function updateDyeExportHandoffUi() {
  const box = document.getElementById("dyeExportHandoff");
  const text = document.getElementById("dyeExportHandoffText");
  if (handedOffDye) {
    const parts = ["dye_program.json"];
    if (handedOffDye.uncertainty_receipt_json) parts.push("dye_uncertainty_receipt.json");
    if (handedOffDye.machine_json) parts.push("custom dye rig JSON");
    text.textContent = `Using ${parts.join(" + ")} from Section 6 (rig: ${handedOffDye.machine}). Choose a local Saved Dye Program JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
}

function clearDyeExportHandoff() {
  const hadHandoff = handedOffDye !== null;
  handedOffDye = null;
  updateDyeExportHandoffUi();
  return hadHandoff;
}

function selectDyeMode() {
  const customMachine = Boolean(document.getElementById("dyeMachineFile").files[0]);
  document.getElementById("dyeMachine").disabled = customMachine;
  const customImage = Boolean(document.getElementById("dyeImageFile").files[0]);
  document.getElementById("dyePreset").disabled = customImage;
  const hasKnitPattern = Boolean(document.getElementById("dyePatternFile").files[0]) || handedOffDyePattern !== null;
  document.getElementById("dyeCourses").disabled = hasKnitPattern;
  document.getElementById("dyeWales").disabled = hasKnitPattern;
  if (!hasKnitPattern && document.getElementById("dyeMode").value === "auto") {
    document.getElementById("dyeMode").value = "circular";
  }
}

function clearDyeResult() {
  cancelDyeBtn.disabled = pendingDyeRequests.size === 0;
  latestOptimizedDye = null;
  useOptimizedDyeBtn.disabled = true;
  clearDownloads(document.getElementById("dyeDownloads"));
  document.getElementById("dyeOut").hidden = true;
  document.getElementById("dyeMetrics").textContent = "";
  document.getElementById("dyePre").textContent = "";
  const tbody = document.querySelector("#dyeParetoTable tbody");
  if (tbody) tbody.textContent = "";
}

function invalidateDye() {
  latestRequestByKind.dye = ++reqId;
  targetByRequest.clear();
  clearDyeResult();
  if (clearDyeExportHandoff()) {
    invalidateDyeExport();
    selectDyeExportMode();
  }
}

function clearDyeExportResult() {
  cancelDyeExportBtn.disabled = pendingDyeExportRequests.size === 0;
  clearDownloads(document.getElementById("dyeExportDownloads"));
  document.getElementById("dyeExportOut").hidden = true;
  document.getElementById("dyeExportSummary").textContent = "";
  document.getElementById("dyeExportPre").textContent = "";
}

function invalidateDyeExport() {
  latestRequestByKind.dye_export = ++reqId;
  clearDyeExportResult();
}

function selectDyeExportMode() {
  const kind = document.getElementById("dyeExportKind").value || "swatch";
  const customMachine = Boolean(document.getElementById("dyeExportMachineFile").files[0]) ||
    (kind === "saved" && Boolean(handedOffDye?.machine_json));
  document.getElementById("dyeExportSwatchInputs").hidden = kind !== "swatch";
  document.getElementById("dyeExportSavedInputs").hidden = kind !== "saved";
  document.getElementById("dyeExportMachine").disabled = customMachine;
}

function bodyDesignMode() {
  const mode = document.getElementById("exportBodyDesignMode").value || "guided";
  if (!["guided", "file"].includes(mode)) throw new Error("Choose design controls or an existing design JSON file.");
  return mode;
}

function selectBodyDesignMode() {
  const guided = (document.getElementById("exportBodyDesignMode").value || "guided") === "guided";
  document.getElementById("bodyDesignControls").hidden = !guided;
  document.getElementById("exportBodyDesignFile").hidden = guided;
  document.getElementById("exportBodyDesign").disabled = guided;
  const garment = document.getElementById("bodyDesign_garment").value || "pullover";
  for (const family of ["pullover", "beanie", "trousers"]) {
    document.getElementById(`bodyDesign_${family}`).hidden = family !== garment;
  }
}

function guidedBodyDesignText() {
  const garment = document.getElementById("bodyDesign_garment").value;
  const values = {};
  const booleans = new Set(["use_priors", "relaxed_after_wash", "has_hood_or_neck_drawstring"]);
  for (const field of [...BODY_KNIT_FIELDS.common, ...BODY_KNIT_FIELDS.gauge]) {
    const input = document.getElementById(`bodyDesign_${field}`);
    values[field] = booleans.has(field) ? input.checked : input.value;
  }
  for (const field of BODY_KNIT_FIELDS[garment] || []) {
    const input = document.getElementById(`bodyDesign_${garment}_${field}`);
    values[field] = booleans.has(field) ? input.checked : input.value;
  }
  const text = JSON.stringify(buildBodyKnitInput(values), null, 2) + "\n";
  if (new TextEncoder().encode(text).byteLength > 256 * 1024) {
    throw new Error("The generated design exceeds the engine's 256 KiB design budget.");
  }
  return text;
}

function invalidateBodyDesign() {
  clearDownloads(document.getElementById("bodyDesignDownloads"));
  invalidateExport();
  selectBodyDesignMode();
}

function shapeDesignMode() {
  const mode = document.getElementById("exportShapeMode").value || "guided";
  if (!["guided", "file"].includes(mode)) throw new Error("Choose shaping controls or an existing shaping JSON file.");
  return mode;
}

function selectShapeDesignMode() {
  const guided = (document.getElementById("exportShapeMode").value || "guided") === "guided";
  const hasQualification = Boolean(document.getElementById("exportQualification").files[0] || handedOffSwatchQualification);
  const manual = document.getElementById("shapeGaugeMode").value === "manual" && !hasQualification;
  document.getElementById("shapeControls").hidden = !guided;
  document.getElementById("shapeFileInputs").hidden = guided;
  document.getElementById("exportShapeConfig").disabled = guided;
  document.getElementById("exportShapeGauge").disabled = guided;
  document.getElementById("shapeYarn").disabled = hasQualification;
  document.getElementById("shapeCam").disabled = hasQualification;
  document.getElementById("shapeGaugeMode").disabled = hasQualification;
  document.getElementById("shapeGaugeInputs").hidden = !manual;
  for (const suffix of ["Wales", "Courses", "YarnTex", "Thickness", "Relaxed"]) {
    document.getElementById(`shapeGauge${suffix}`).disabled = !manual;
  }
  document.getElementById("shapeGaugeNote").textContent = hasQualification
    ? "The selected swatch supplies gauge, yarn lot and cam setting. The engine checks its evidence, washed state and exact machine/material identities."
    : manual
      ? "Enter the relaxed gauge for your yarn. Production machine compilation still requires a qualified washed swatch; gauge entries alone do not establish qualification."
      : "Without a swatch qualification, the engine uses an unmeasured machine-profile gauge. This is available for exploratory hand-knit shaping; production machines still require a qualified washed swatch.";
}

function guidedShapeChoices(machine, hasQualification) {
  const defaults = PANEL_MACHINE_DEFAULTS[machine];
  if (!defaults) throw new Error("Choose a supported shaping machine.");
  const name = document.getElementById("shapeName").value.trim();
  if (!name) throw new Error("Pattern Name is required.");
  const wearerAgeClass = document.getElementById("shapeAgeClass").value;
  if (!["infant_under3", "child3_to14", "adult"].includes(wearerAgeClass)) {
    throw new Error("Choose an explicit wearer age class before shaping.");
  }
  const carrier = document.getElementById("shapeCarrier").value.trim();
  if (!carrier) throw new Error("Primary Carrier is required.");
  const drawstring = Boolean(document.getElementById("shapeDrawstring").checked);
  if (drawstring && wearerAgeClass !== "adult") {
    throw new Error("Hood or neck drawstrings are not permitted for infant or child garments.");
  }
  const gaugeMode = document.getElementById("shapeGaugeMode").value || "automatic";
  if (!["automatic", "manual"].includes(gaugeMode)) throw new Error("Choose a supported gauge source.");
  const config = {
    name,
    wearer_age_class: wearerAgeClass,
    carrier_id: carrier,
    max_idt_flips: parseIntRange("shapeMaxIdtFlips", "Maximum Intrinsic Edge Flips", 0, 100000),
    has_hood_or_neck_drawstring: drawstring,
  };
  if (!hasQualification) {
    const yarn = document.getElementById("shapeYarn").value.trim();
    if (!yarn) throw new Error("Yarn ID is required when no swatch qualification is supplied.");
    config.yarn_id = yarn;
    config.cam_setting = parseFiniteInput("shapeCam", "Cam Setting");
  }
  // Omitting gauge delegates the qualified-swatch/profile choice to the native authority.
  return {
    config,
    ...(!hasQualification && gaugeMode === "manual"
      ? { gauge: readDraftGauge("shape", defaults.needle_pitch_mm) }
      : {}),
  };
}

function selectExportMode() {
  const kind = document.getElementById("exportKind").value || "saved";
  document.getElementById("exportSavedInputs").hidden = kind !== "saved";
  document.getElementById("exportShapeInputs").hidden = kind !== "shape";
  document.getElementById("exportMeasuredInputs").hidden = kind !== "measured";
  document.getElementById("exportMachine").disabled = kind === "measured";
  selectBodyDesignMode();
  selectShapeDesignMode();
  updateExportPatternHandoffUi();
  updateExportQualificationHandoffUi();
}

function updateShellHandoffUi() {
  const box = document.getElementById("exportShellHandoff");
  const text = document.getElementById("exportShellHandoffText");
  if (handedOffShell) {
    const openingNote = `${handedOffShell.ring_count} openings; source branching and machine feasibility are checked during shaping`;
    text.textContent = `Using extracted shell.json from Section 8 (SHA-256 ${handedOffShell.shell_sha256.slice(0, 12)}…, ${openingNote}). Choose a local 3D Shell JSON file above to override.`;
    box.hidden = false;
  } else {
    text.textContent = "";
    box.hidden = true;
  }
}

function clearShellHandoff() {
  const hadHandoff = handedOffShell !== null;
  handedOffShell = null;
  updateShellHandoffUi();
  return hadHandoff;
}

function clearShellResult() {
  cancelShellBtn.disabled = pendingShellRequests.size === 0;
  latestExtractedShell = null;
  useExtractedShellBtn.disabled = true;
  clearDownloads(document.getElementById("shellDownloads"));
  document.getElementById("shellOut").hidden = true;
  document.getElementById("shellSummary").textContent = "";
  document.getElementById("shellPre").textContent = "";
}

function invalidateShell() {
  latestRequestByKind.shell = ++reqId;
  clearShellResult();
  if (clearShellHandoff()) {
    invalidateExport();
  }
}

function selectShellMode() {
  const kind = document.getElementById("shellKind").value || "anny";
  document.getElementById("shellAnnyInputs").hidden = kind !== "anny";
  document.getElementById("shellExplicitInputs").hidden = kind !== "explicit";
}

// A pending or refused transfer must never fall through to a measurements-only
// draft or a newly fitted drape. Only an explicit clear restores manual inputs.
let photoBody = null;
function bodyInputs(section) {
  return {
    fit: document.getElementById(section + "BodyFit"),
    model: document.getElementById(section === "export" ? "exportBodyModel" : section + "Model"),
    consent: document.getElementById(section + "PhotoConsent"),
  };
}

function bodySources(section) {
  const { fit, model, consent } = bodyInputs(section);
  if (!photoBody) return { fit: fit.files[0], model: model.files[0] };
  if (!photoBody.fit) throw new Error("Photo body unavailable. Check the transfer or clear it to choose local files.");
  if (!consent.checked) throw new Error("Confirm the wearer for the body from Photo in this section first.");
  return photoBody;
}

function resetPhotoConsent(section) {
  const { consent } = bodyInputs(section);
  consent.checked = false;
  consent.disabled = !photoBody?.fit ||
    (section !== "shell" && !document.getElementById(section + "Measurements").files.length);
}

function showPhotoBody(sources, message) {
  photoBody = sources;
  document.getElementById("photoBodyImport").hidden = !sources;
  document.getElementById("photoBodyStatus").textContent = message;
  document.getElementById("photoBodyActions").hidden = !sources?.fit;
  const files = document.getElementById("photoBodyFiles");
  clearDownloads(files);
  if (sources?.fit) {
    makeDownload(files, "body-fit-report.json", sources.fit, "application/json");
    makeDownload(files, "body-model.ftxbody", sources.model, "application/octet-stream");
  }
  for (const section of ["export", "drape", "shell"]) {
    const { fit, model, consent } = bodyInputs(section);
    fit.parentElement.hidden = model.parentElement.hidden = Boolean(sources);
    consent.parentElement.hidden = !sources;
    resetPhotoConsent(section);
  }
}

function clearPhotoBody() {
  showPhotoBody(null, "");
  // Returning a drape receipt switches Section 4 to saved-pattern mode
  // while Section 5 can still hold the original Photo-sized garment.
  if (document.getElementById("exportKind").value === "measured" ||
      handedOffDrapePattern?.source_pattern_section === "Photo") invalidateExport();
  if (document.getElementById("shellKind").value === "anny") invalidateShell();
  invalidateDrape();
  clearError();
  statusEl.textContent = "Photo body cleared. Choose local files for the next run.";
}

function receivePhotoBody() {
  const url = new URL(window.location.href);
  if (!url.searchParams.has("bodyFitImport")) return;
  const token = url.searchParams.get("bodyFitImport");
  url.searchParams.delete("bodyFitImport");
  window.history.replaceState(window.history.state, "", url);
  function detach() {
    window.removeEventListener("message", receive);
    window.opener = null;
  }
  function receive(event) {
    const m = event.data;
    if (!window.opener || event.source !== window.opener || event.origin !== url.origin || m?.token !== token ||
        !["ftx-body-fit-sources", "ftx-body-fit-sources-cancelled"].includes(m.type)) return;
    detach();
    if (m.type === "ftx-body-fit-sources-cancelled") {
      showPhotoBody({}, "The fit changed before transfer. Start again from Photo or switch to local files.");
      return;
    }
    // Photo snapshots both inputs as Blobs. Never retain a disk-backed File
    // whose contents could change between drafting and shell extraction.
    const snapshot = (blob, limit) => blob instanceof Blob && !(blob instanceof File) && blob.size > 0 && blob.size <= limit;
    if (!snapshot(m.fit, MAX_SHELL_INPUT_BYTES) || !snapshot(m.model, MAX_ANNY_MODEL_BYTES)) {
      showPhotoBody({}, "Expected a report up to 16 MiB and a matching model up to 512 MiB from Photo.");
      return;
    }
    showPhotoBody({ fit: m.fit, model: m.model }, "Received the report and model for this tab only. Keep both downloads private.");
  }
  document.getElementById("clearPhotoBody").addEventListener("click", () => {
    detach();
    clearPhotoBody();
  });
  for (const [link, select, mode] of [["photoBodyDraft", "exportKind", "measured"], ["photoBodyShell", "shellKind", "anny"]]) {
    document.getElementById(link).addEventListener("click", () => {
      const input = document.getElementById(select);
      if (input.value === mode) return;
      input.value = mode;
      input.dispatchEvent(new Event("change"));
    });
  }
  window.addEventListener("pagehide", () => {
    detach();
    if (photoBody) showPhotoBody({}, "The transfer expired. Reopen from Photo or switch to local files.");
  }, { once: true });
  if (url.origin === "null" || !/^[0-9a-f]{32}$/.test(token) || !window.opener) {
    detach();
    showPhotoBody({}, "Open Knitting from an accepted fit in Photo or switch to local files.");
    return;
  }
  showPhotoBody({}, "Waiting for the report and model. Keep Photo open until both arrive.");
  window.addEventListener("message", receive);
  window.opener.postMessage({ type: "ftx-body-fit-sources-ready", token }, url.origin);
}

function buildPresetPixels(preset, w, h) {
  const pixels = [];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (preset === "horizon") {
        pixels.push(y < Math.floor(h / 2) ? [34, 118, 188] : [224, 166, 48]);
      } else if (preset === "checker") {
        const hi = ((x < w / 2) ^ (y < h / 2)) !== 0;
        pixels.push(hi ? [188, 48, 62] : [238, 224, 186]);
      } else {
        const t = h > 1 ? y / (h - 1) : 0;
        pixels.push([
          Math.round(45 + 195 * t),
          Math.round(62 + 120 * (1 - Math.abs(2 * t - 1))),
          Math.round(168 * (1 - t) + 38 * t),
        ]);
      }
    }
  }
  return pixels;
}

function drawGridCanvas(canvas, cols, rows, rgbList) {
  const ctx = canvas.getContext("2d");
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  const cw = canvas.width / cols;
  const ch = canvas.height / rows;
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const rgb = rgbList[r * cols + c] || [220, 220, 220];
      ctx.fillStyle = `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
      ctx.fillRect(Math.floor(c * cw), Math.floor(r * ch), Math.ceil(cw), Math.ceil(ch));
    }
  }
}

const BLOCKED_SVG_TAGS = new Set([
  "parsererror",
  "script",
  "foreignobject",
  "iframe",
  "object",
  "embed",
  "animate",
  "set",
]);

function renderSvg(container, svgText) {
  if (typeof DOMParser === "function") {
    const parsed = new DOMParser().parseFromString(String(svgText || ""), "image/svg+xml");
    const root = parsed.documentElement;
    if (
      !root ||
      String(root.localName || root.nodeName || "").toLowerCase() !== "svg" ||
      (root.namespaceURI && root.namespaceURI !== "http://www.w3.org/2000/svg")
    ) {
      throw new Error("Refused malformed or unsafe SVG chart payload.");
    }
    const nodes = [root, ...Array.from(parsed.querySelectorAll("*"))];
    for (const el of nodes) {
      const tag = String(el.localName || el.nodeName || "").toLowerCase();
      if (BLOCKED_SVG_TAGS.has(tag)) {
        throw new Error("Refused malformed or unsafe SVG chart payload.");
      }
      for (const attr of Array.from(el.attributes || [])) {
        const name = String(attr.name || "").toLowerCase();
        const val = String(attr.value || "").trim().toLowerCase();
        if (
          name.startsWith("on") ||
          ((name === "href" || name === "xlink:href") &&
            (val.startsWith("javascript:") || val.startsWith("data:")))
        ) {
          throw new Error("Refused malformed or unsafe SVG chart payload.");
        }
      }
    }
    container.replaceChildren(document.importNode(root, true));
    return;
  }
  container.textContent = String(svgText || "");
}

// Rust hashes the source strings. Blob.text() drops a leading BOM and silently
// replaces malformed UTF-8, which changes the bytes bound to a receipt.
async function readSourceText(file) {
  const bytes = await file.arrayBuffer();
  try {
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    throw new Error("The selected source contains invalid UTF-8. Save it as UTF-8 and try again.");
  }
}

function parseFiniteInput(id, label) {
  const raw = document.getElementById(id).value.trim();
  if (!raw) throw new Error(`${label} is required.`);
  const value = Number(raw);
  if (!Number.isFinite(value)) throw new Error(`${label} must be a finite number.`);
  return value;
}

function parseIntRange(id, label, min, max) {
  const value = parseFiniteInput(id, label);
  if (!Number.isInteger(value) || value < min || value > max) {
    throw new Error(`${label} must be an integer between ${min} and ${max}.`);
  }
  return value;
}

const editedDraftGauges = new Set();
const editedShapeSettings = new Set();

function applyShapeMachineDefaults() {
  const defaults = PANEL_MACHINE_DEFAULTS[document.getElementById("exportMachine").value];
  if (!defaults) return;
  for (const [id, key] of [["shapeCarrier", "carrier_id"], ["shapeCam", "cam_setting"]]) {
    if (!editedShapeSettings.has(id)) document.getElementById(id).value = String(defaults[key]);
  }
}

function applyDraftGaugePrior(prefix) {
  if (editedDraftGauges.has(prefix)) return;
  const machine = document.getElementById(`${prefix}Machine`).value;
  const defaults = PANEL_MACHINE_DEFAULTS[machine];
  if (!defaults) return;
  document.getElementById(`${prefix}GaugeWales`).value = String(defaults.wales_per_100mm);
  document.getElementById(`${prefix}GaugeCourses`).value = String(defaults.courses_per_100mm);
}

function readDraftGauge(prefix, needlePitchMm) {
  const gauge = { needle_pitch_mm: needlePitchMm };
  for (const [suffix, key, label, optional] of [
    ["Wales", "wales_per_100mm", "Gauge stitches per 100 mm", false],
    ["Courses", "courses_per_100mm", "Gauge rows per 100 mm", false],
    ["YarnTex", "yarn_tex", "Yarn linear density (tex)", true],
    ["Thickness", "thickness_mm", "Relaxed fabric thickness (mm)", true],
  ]) {
    const raw = document.getElementById(`${prefix}Gauge${suffix}`).value.trim();
    if (optional && !raw) continue;
    if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(raw) ||
        !Number.isFinite(Number(raw)) || Number(raw) <= 0) {
      throw new Error(`${label} must be a positive finite decimal number.`);
    }
    gauge[key] = Number(raw);
  }
  gauge.relaxed_after_wash = Boolean(document.getElementById(`${prefix}GaugeRelaxed`).checked);
  return gauge;
}

function syncDraftGaugeControls(prefix) {
  const hasQualification = Boolean(document.getElementById(`${prefix}Qualification`).files[0]);
  for (const suffix of ["Wales", "Courses", "YarnTex", "Thickness", "Relaxed"]) {
    document.getElementById(`${prefix}Gauge${suffix}`).disabled = hasQualification;
  }
}

function renderSwatch(res, swatchContext) {
  const out = document.getElementById("swatchOut");
  const dl = document.getElementById("swatchDownloads");
  const svgBox = document.getElementById("swatchSvgBox");
  const pre = document.getElementById("swatchPre");
  // Retire prior downloads even when an outdated engine's response is refused.
  latestGeneratedSwatchTemplate = null;
  useGeneratedSwatchTemplateBtn.disabled = true;
  if (latestSwatchTemplate?.origin !== "imported") resetSwatchRecordSource();
  latestSwatchKnit = null;
  useSwatchForDyeBtn.disabled = true;
  clearDownloads(dl);
  out.hidden = true;
  if (res.machine_executable !== false || res.cert?.hardware_execution_authorized !== false) {
    throw new Error("This engine returned an unqualified machine export. Rebuild and reload the current WASM bundle.");
  }
  if (res.kc_text && (typeof res.kc_text !== "string" || !res.kc_text.startsWith("HOME\nRACK:0\n") ||
      res.kcode_verification?.schema !== "ftx-kniterate-readback/1" ||
      res.kcode_verification.hardware_execution_authorized !== false ||
      res.kcode_verification.program_sha256 !== res.knitout_sha256 ||
      res.kcode_verification.kc_sha256 !== res.kc_sha256 ||
      res.kcode_verification.takedown?.kc_sha256 !== res.kc_sha256 ||
      res.kcode_verification.takedown.physical_takedown_calibrated !== false ||
      res.kcode_verification.takedown.machine_sha256 !== res.cert.machine_sha256 ||
      !/^[a-f0-9]{64}$/.test(res.kc_sha256 || ""))) {
    throw new Error("The KCode file is missing its source-bound read-back verification. Rebuild and reload the current WASM bundle.");
  }
  if (typeof res.pattern_json !== "string") {
    throw new Error("This engine omitted the saved pattern. Rebuild and reload the current WASM bundle.");
  }
  if (res.ayab_png_base64 && (!res.ayab_checklist ||
      res.ayab_checklist.automated_needle_selection !== false ||
      typeof res.ayab_instructions_text !== "string" || !res.ayab_instructions_text.trim() ||
      typeof res.ayab_schedule_csv !== "string" || !res.ayab_schedule_csv.trim())) {
    throw new Error("The AYAB export is missing its operator instructions or pass schedule. Update the knitting engine and generate the swatch again.");
  }
  renderSvg(svgBox, res.chart_svg);
  makeDownload(dl, "swatch.knit.json", res.pattern_json, "application/json");
  makeDownload(dl, "swatch.k", res.knitout_text, "text/plain");
  if (res.kc_text) {
    makeDownload(dl, "swatch.kc", res.kc_text, "text/plain");
    makeDownload(dl, "kcode_verification.json", JSON.stringify(res.kcode_verification, null, 2), "application/json");
  }
  if (res.backend_export_refusal) {
    makeDownload(dl, "backend_export_refusal.json", JSON.stringify(res.backend_export_refusal, null, 2), "application/json");
  }
  if (res.ayab_png_base64) {
    makeDownload(dl, "swatch_ayab.png", decodeBase64Bytes(res.ayab_png_base64), "image/png");
  }
  if (res.ayab_checklist) {
    makeDownload(dl, "ayab_session_checklist.json", JSON.stringify(res.ayab_checklist, null, 2), "application/json");
  }
  if (res.ayab_instructions_text) {
    makeDownload(dl, "ayab_instructions.txt", res.ayab_instructions_text, "text/plain");
  }
  if (res.ayab_schedule_csv) {
    makeDownload(dl, "ayab_schedule.csv", res.ayab_schedule_csv, "text/csv");
  }
  if (res.vendor_handoff_manifest) {
    makeDownload(dl, "vendor_handoff_manifest.json", JSON.stringify(res.vendor_handoff_manifest, null, 2), "application/json");
  }
  makeDownload(dl, "swatch_chart.svg", res.chart_svg, "image/svg+xml");
  makeDownload(dl, "swatch_cert.json", JSON.stringify(res.cert, null, 2), "application/json");
  makeDownload(dl, "swatch_qualification_template.json", JSON.stringify(res.qualification_template, null, 2), "application/json");

  const conversionNotice = res.backend_export_refusal
    ? `Machine conversion required [${res.backend_export_refusal.code}]: ${res.backend_export_refusal.message}\n${(res.backend_export_refusal.repairs || []).join("\n")}\n\n`
    : res.kc_text ? "KCode pass and needle read-back verified; physical machine qualification remains required.\n\n"
    : res.ayab_checklist ? "Manual Brother knitting: use the operator instructions and pass schedule. The PNG is a source reference; automated needle selection is disabled.\n\n" : "";
  pre.textContent =
    conversionNotice +
    `=== Certificate (hardware_execution_authorized=${res.cert.hardware_execution_authorized}) ===\n` +
    JSON.stringify(res.cert, null, 2) +
    "\n\n=== Knitout v2 (first 40 lines) ===\n" +
    res.knitout_text.split("\n").slice(0, 40).join("\n");
  if (typeof res.pattern_json === "string" && res.pattern_json.trim()) {
    let swatchName = "swatch.knit.json";
    try {
      const parsedDoc = JSON.parse(res.pattern_json);
      if (typeof parsedDoc?.name === "string" && parsedDoc.name.trim()) {
        swatchName = parsedDoc.name.trim();
      }
    } catch {
      swatchName = "swatch.knit.json";
    }
    const knitMachine = swatchContext?.machine ||
      (typeof res.machine?.id === "string" ? res.machine.id : "");
    latestSwatchKnit = {
      pattern_json: res.pattern_json,
      pattern_sha256: typeof res.pattern_sha256 === "string" ? res.pattern_sha256 : "",
      pattern_name: swatchName,
      knitout_text: typeof res.knitout_text === "string" && res.knitout_text.trim() ? res.knitout_text : null,
      knit_machine: knitMachine || null,
      wearer_age_class: "calibration_swatch_only",
      receipt_json: null,
      source_section: "Section 1",
    };
    useSwatchForDyeBtn.disabled = false;
  }
  out.hidden = false;
  try {
    const source = swatchTemplateSource(
      res.qualification_template, "Current generated swatch kit", swatchContext?.machine || null,
      swatchContext?.cam_settings || null, "generated",
    );
    if (source.machine_sha256 !== res.cert.machine_sha256 ||
        (swatchContext?.material_sha256 && source.material_sha256 !== swatchContext.material_sha256)) {
      throw new Error("The qualification template does not match this kit's source identities.");
    }
    latestGeneratedSwatchTemplate = source;
    useGeneratedSwatchTemplateBtn.disabled = false;
    if (latestSwatchTemplate?.origin !== "imported") {
      document.getElementById("swatchTemplateFile").value = "";
      adoptSwatchTemplate(source);
    }
  } catch (error) {
    if (latestSwatchTemplate?.origin !== "imported") {
      document.getElementById("swatchRecordSource").textContent =
        `The kit remains available. Measurement recording is unavailable: ${String(error?.message || error)}`;
    }
  }
}

function clearPanelResult() {
  latestPanelKnit = null;
  usePanelForExportBtn.disabled = true;
  usePanelForDrapeBtn.disabled = true;
  usePanelForDyeBtn.disabled = true;
  usePanelForInspectBtn.disabled = true;
  clearDownloads(document.getElementById("panelDownloads"));
  document.getElementById("panelSvgBox").replaceChildren();
  document.getElementById("panelSummary").textContent = "";
  document.getElementById("panelPre").textContent = "";
  document.getElementById("panelOut").hidden = true;
}

function invalidatePanel() {
  latestRequestByKind.panel = ++reqId;
  panelContextByRequest.clear();
  clearPanelResult();
  if ((handedOffExportPattern?.source_section === "Section 2" ||
       handedOffExportPattern?.source_pattern_section === "Section 2") && clearExportPatternHandoff()) {
    invalidateExport();
  }
  if ((handedOffDrapePattern?.source_section === "Section 2" ||
       handedOffDrapePattern?.source_pattern_section === "Section 2") && clearDrapePatternHandoff()) {
    invalidateSurface();
    invalidateDrape();
  }
  if (handedOffDyePattern?.source_section === "Section 2" && clearDyePatternHandoff()) {
    invalidateDye();
    selectDyeMode();
  }
  if (handedOffInspectPattern?.source_section === "Section 2" && clearInspectPatternHandoff()) {
    invalidateInspect();
  }
}

function renderPanel(res, panelContext) {
  const out = document.getElementById("panelOut");
  const dl = document.getElementById("panelDownloads");
  clearPanelResult();
  if (typeof res.pattern_json !== "string") {
    throw new Error("This engine omitted the saved pattern. Rebuild and reload the current WASM bundle.");
  }
  if ((res.cert || res.metadata?.qualification_sha256) && (
    !res.metadata?.qualification_sha256 || res.cert?.qualification_sha256 !== res.metadata.qualification_sha256 ||
    res.cert?.hardware_execution_authorized !== false || res.cert?.physical_knitting_validated !== false
  )) {
    throw new Error("The panel certificate does not match its retained swatch qualification.");
  }
  renderSvg(document.getElementById("panelSvgBox"), res.chart_svg);
  if (dl) {
    makeDownload(dl, "panel.knit.json", res.pattern_json, "application/json");
    makeDownload(dl, "panel_chart.svg", res.chart_svg, "image/svg+xml");
    makeDownload(dl, "panel_instructions.txt", res.instructions_text, "text/plain");
    makeDownload(dl, "panel_metadata.json", JSON.stringify(res.metadata, null, 2), "application/json");
    if (res.texture_report) {
      makeDownload(dl, "panel_texture_report.json", JSON.stringify(res.texture_report, null, 2) + "\n", "application/json");
    }
    if (res.cert) makeDownload(dl, "panel_cert.json", JSON.stringify(res.cert, null, 2), "application/json");
  }
  const construction = res.metadata?.neckline_construction === "held_center_tuck_anchored_shoulders"
    ? "a panel with tuck-anchored shoulder short rows and held center neckline loops; manual finishing required"
    : res.metadata?.neckline_construction === "center_loops_held_separate_shoulder_carriers"
      ? "a panel with held center neckline loops and separate shoulder carriers; manual finishing required"
      : "a straight-top panel";
  const shaping = res.metadata?.connected_split_count !== undefined
    ? ` · ${res.metadata.connected_split_count} connected split increases` +
      (Number(res.metadata.cast_on_increase_count) > 0 ? ` · ${res.metadata.cast_on_increase_count} cast-on increases` : "")
    : "";
  const swatch = res.metadata?.qualification_sha256
    ? ` · swatch lot ${res.metadata.yarn_lot_id} · machine program verified for this qualification`
    : "";
  const textureReport = res.texture_report;
  const floatParts = [];
  if (Number.isFinite(textureReport?.max_float_mm) && textureReport.max_float_mm > 0) {
    floatParts.push(`max float ${textureReport.max_float_mm.toFixed(1)} mm`);
  }
  if (Number.isInteger(textureReport?.trapped_float_cells) && textureReport.trapped_float_cells > 0) {
    floatParts.push(`${textureReport.trapped_float_cells} trapped cells`);
  }
  if (Array.isArray(textureReport?.float_warnings) && textureReport.float_warnings.length > 0) {
    floatParts.push(`${textureReport.float_warnings.length} float warning(s)`);
  }
  const floatDetail = floatParts.length ? `, ${floatParts.join(", ")}` : "";
  const ribKindSummary = res.metadata?.rib_kind
    ? ` · rib ${res.metadata.rib_kind}`
    : "";
  const texture = textureReport?.texture_name
    ? ` · texture ${textureReport.texture_name} (${textureReport.modified_stitches} stitches modified${floatDetail})`
    : "";
  document.getElementById("panelSummary").textContent =
    `Drafted ${res.stitch_count} stitches for ${construction}${shaping}${ribKindSummary}${texture}${swatch} · doc SHA-256 ${res.doc_sha256.slice(0, 12)}… · SVG checks=${res.svg_checks_passed} · fit_claimed=${res.fit_claimed}`;
  const textureBlock = res.texture_report
    ? "\n\n=== Texture Report ===\n" + JSON.stringify(res.texture_report, null, 2)
    : "";
  document.getElementById("panelPre").textContent =
    JSON.stringify(res.metadata, null, 2) + textureBlock + "\n\n" + res.instructions_text;
  if (res.pattern_json.trim()) {
    let panelName = "panel.knit.json";
    let parsedAgeClass = null;
    try {
      const parsedDoc = JSON.parse(res.pattern_json);
      if (typeof parsedDoc?.name === "string" && parsedDoc.name.trim()) {
        panelName = parsedDoc.name.trim();
      }
      if (["calibration_swatch_only", "infant_under3", "child3_to14", "adult"].includes(parsedDoc?.wearer_age_class)) {
        parsedAgeClass = parsedDoc.wearer_age_class;
      }
    } catch {
      parsedAgeClass = null;
    }
    latestPanelKnit = {
      pattern_json: res.pattern_json,
      pattern_sha256: typeof res.doc_sha256 === "string" ? res.doc_sha256 : "",
      pattern_name: panelName,
      wearer_age_class: parsedAgeClass,
      machine: panelContext?.machine || null,
      source_section: "Section 2",
    };
    usePanelForExportBtn.disabled = false;
    usePanelForDrapeBtn.disabled = false;
    usePanelForDyeBtn.disabled = false;
    usePanelForInspectBtn.disabled = false;
  }
  out.hidden = false;
}

function mirrorOutlineRight(right) {
  return [...right, ...right.slice().reverse().filter(([x]) => x !== 0).map(([x, y]) => [-x, y])];
}

function buildFivePointStarOutline(outerRadiusMm, innerRadiusMm) {
  const raw = Array.from({ length: 10 }, (_, i) => {
    const angle = Math.PI / 2 + (i * Math.PI) / 5;
    const radius = i % 2 === 0 ? outerRadiusMm : innerRadiusMm;
    return [
      Math.round(100 * radius * Math.cos(angle)) / 100,
      Math.round(100 * radius * Math.sin(angle)) / 100,
    ];
  });
  const hemY = Math.min(...raw.map(([, y]) => y));
  return raw.map(([x, y]) => [x, Math.round(100 * (y - hemY)) / 100]);
}

const OUTLINE_PRESETS = Object.freeze({
  scoop_neck_front: mirrorOutlineRight([
    [115, 0], [124, 145], [108, 152], [98, 172], [94, 195], [94, 250], [45, 250], [40, 220], [25, 202], [0, 197],
  ]),
  v_neck_front: mirrorOutlineRight([
    [115, 0], [125, 145], [104, 160], [95, 185], [95, 250], [48, 250], [0, 160],
  ]),
  a_line_panel: mirrorOutlineRight([[140, 0], [94, 240]]),
  raglan_front: mirrorOutlineRight([[110, 0], [121, 140], [53, 250], [0, 236]]),
  sleeve_with_cap: mirrorOutlineRight([
    [52, 0], [95, 169], [91, 187], [72, 201], [53, 221], [33, 239], [15, 250],
  ]),
  heart: mirrorOutlineRight([
    [7, 0], [85, 72], [125, 116], [131, 146], [123, 172], [98, 194], [76, 200], [52, 194], [26, 174], [0, 148],
  ]),
  five_point_star: buildFivePointStarOutline(110, 65),
  three_prong_crown: mirrorOutlineRight([
    [125, 0], [125, 145], [109, 200], [70, 110], [16, 203], [0, 220],
  ]),
});

const OUTLINE_SVG_PRESETS = Object.freeze({
  curved_scoop_bodice_svg:
    "M -110 0 L 110 0 Q 102 -75 116 -145 C 102 -156 94 -174 94 -240 L 45 -240 Q 32 -192 0 -192 Q -32 -192 -45 -240 L -94 -240 C -94 -174 -102 -156 -116 -145 Q -102 -75 -110 0 Z",
});

function outlinePresetText(key) {
  if (Object.hasOwn(OUTLINE_PRESETS, key)) return JSON.stringify(OUTLINE_PRESETS[key]);
  if (Object.hasOwn(OUTLINE_SVG_PRESETS, key)) return OUTLINE_SVG_PRESETS[key];
  return null;
}

function clearOutlineResult() {
  cancelOutlineBtn.disabled = pendingOutlineRequests.size === 0;
  latestOutlineKnit = null;
  useOutlineForExportBtn.disabled = true;
  useOutlineForDrapeBtn.disabled = true;
  useOutlineForDyeBtn.disabled = true;
  useOutlineForInspectBtn.disabled = true;
  clearDownloads(document.getElementById("outlineDownloads"));
  document.getElementById("outlineSvgBox").replaceChildren();
  document.getElementById("outlineSummary").textContent = "";
  document.getElementById("outlinePre").textContent = "";
  document.getElementById("outlineOut").hidden = true;
}

function invalidateOutline() {
  latestRequestByKind.outline = ++reqId;
  outlineContextByRequest.clear();
  clearOutlineResult();
  if ((handedOffExportPattern?.source_section === "Section 2b" ||
       handedOffExportPattern?.source_pattern_section === "Section 2b") && clearExportPatternHandoff()) {
    invalidateExport();
  }
  if ((handedOffDrapePattern?.source_section === "Section 2b" ||
       handedOffDrapePattern?.source_pattern_section === "Section 2b") && clearDrapePatternHandoff()) {
    invalidateSurface();
    invalidateDrape();
  }
  if (handedOffDyePattern?.source_section === "Section 2b" && clearDyePatternHandoff()) {
    invalidateDye();
    selectDyeMode();
  }
  if (handedOffInspectPattern?.source_section === "Section 2b" && clearInspectPatternHandoff()) {
    invalidateInspect();
  }
}

function buildOutlineOverlaySvg(points, fidelity, parsedDoc) {
  const pitch = fidelity.wale_pitch_mm;
  const h = fidelity.course_height_mm;
  const pad = Math.max(pitch, h);
  let xLo = Infinity;
  let xHi = -Infinity;
  let yBottom = fidelity.hem_y_mm;
  let yTop = fidelity.hem_y_mm + fidelity.formed_courses * h;
  for (const [x, y] of points) {
    if (x < xLo) xLo = x;
    if (x > xHi) xHi = x;
    if (y < yBottom) yBottom = y;
    if (y > yTop) yTop = y;
  }
  for (const row of fidelity.rows) {
    for (const [l, r] of row.knitted_mm) {
      if (l < xLo) xLo = l;
      if (r > xHi) xHi = r;
    }
  }
  xLo -= pad;
  xHi += pad;
  yBottom -= pad;
  yTop += pad;
  const width = Math.max(xHi - xLo, 1);
  const height = Math.max(yTop - yBottom, 1);
  const line = Math.min(pitch, h) * 0.18;
  const parts = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${xLo.toFixed(2)} ${(-yTop).toFixed(2)} ${width.toFixed(2)} ${height.toFixed(2)}">`,
    "<title>Outline fidelity at blocked gauge</title>",
    `<desc>Each blue cell is one knitted stitch; teal cells mark contrast yarn. The dashed line is the target outline. Orange marks course ${fidelity.worst_course}, the worst edge error (${fidelity.max_edge_error_mm.toFixed(3)} mm).</desc>`,
    `<defs><pattern id="outlineWaleGrid" patternUnits="userSpaceOnUse" x="${fidelity.origin_x_mm.toFixed(3)}" y="${(-fidelity.hem_y_mm).toFixed(3)}" width="${pitch.toFixed(4)}" height="${h.toFixed(4)}"><rect width="${pitch.toFixed(4)}" height="${h.toFixed(4)}" fill="#97cddd"/><path d="M0 0 H${pitch.toFixed(4)} M0 0 V${h.toFixed(4)}" stroke="#327486" stroke-width="${line.toFixed(3)}"/></pattern></defs>`,
  ];
  const rowTopByCourse = new Map();
  for (const row of fidelity.rows) {
    const y = -(fidelity.hem_y_mm + row.y_mm + h / 2);
    rowTopByCourse.set(row.course, y);
    for (const [l, r] of row.knitted_mm) {
      parts.push(`<rect x="${l.toFixed(3)}" y="${y.toFixed(3)}" width="${Math.max(0, r - l).toFixed(3)}" height="${h.toFixed(4)}" fill="url(#outlineWaleGrid)"/>`);
    }
  }
  if (Array.isArray(parsedDoc?.stitches) && parsedDoc.stitches.length > 0) {
    const primaryYarn = parsedDoc.stitches.find((s) => typeof s?.yarn_id === "string" && s.yarn_id)?.yarn_id || null;
    if (primaryYarn) {
      for (const st of parsedDoc.stitches) {
        if (!st || st.course === 0) continue;
        const isContrast = st.yarn_id !== primaryYarn || (Array.isArray(st.carrier_ids) && st.carrier_ids.length > 1);
        if (!isContrast) continue;
        if (!Number.isInteger(st.course) || !Number.isInteger(st.wale)) continue;
        const y = rowTopByCourse.get(st.course);
        if (!Number.isFinite(y)) continue;
        const x = fidelity.origin_x_mm + st.wale * pitch;
        parts.push(`<rect x="${x.toFixed(3)}" y="${y.toFixed(3)}" width="${pitch.toFixed(4)}" height="${h.toFixed(4)}" fill="#235c73" fill-opacity="0.72"/>`);
      }
    }
  }
  for (const row of fidelity.rows) {
    if (row.course !== fidelity.worst_course) continue;
    const yMid = -(fidelity.hem_y_mm + row.y_mm);
    for (const [l, r] of row.knitted_mm) {
      parts.push(`<path data-worst-course="${row.course}" d="M${l.toFixed(3)} ${yMid.toFixed(3)} H${r.toFixed(3)}" stroke="#b74210" stroke-width="${(3 * line).toFixed(3)}"/>`);
    }
  }
  if (points.length >= 3) {
    const polyPoints = points.map(([x, y]) => `${x.toFixed(3)},${(-y).toFixed(3)}`).join(" ");
    parts.push(`<polygon id="outlineTarget" points="${polyPoints}" fill="none" stroke="#20242b" stroke-width="${(line * 2).toFixed(3)}" stroke-dasharray="${pitch.toFixed(3)} ${(pitch / 2).toFixed(3)}"/>`);
  }
  parts.push("</svg>");
  return parts.join("\n");
}

function renderOutline(res, outlineContext) {
  clearOutlineResult();
  if (!res || res.fit_claimed !== false || res.hardware_execution_authorized !== false) {
    throw new Error("The engine returned an unsupported outline panel claim. Rebuild and reload the current WASM bundle.");
  }
  const f = res.fidelity;
  const validRows = Array.isArray(f?.rows) && f.rows.every((row) =>
    Number.isInteger(row?.course) && Number.isFinite(row?.y_mm) &&
    Array.isArray(row?.knitted_mm) && row.knitted_mm.every((span) =>
      Array.isArray(span) && span.length === 2 && Number.isFinite(span[0]) && Number.isFinite(span[1])));
  if (typeof res.pattern_json !== "string" || !res.pattern_json.trim() ||
      !/^[a-f0-9]{64}$/.test(res.doc_sha256 || "") ||
      !Number.isInteger(res.stitch_count) || res.stitch_count <= 0 ||
      !f || !validRows ||
      !Number.isFinite(f.wale_pitch_mm) || f.wale_pitch_mm <= 0 ||
      !Number.isFinite(f.course_height_mm) || f.course_height_mm <= 0 ||
      !Number.isFinite(f.origin_x_mm) || !Number.isFinite(f.hem_y_mm) ||
      !Number.isFinite(f.max_edge_error_mm) || !Number.isFinite(f.mean_edge_error_mm) ||
      !Number.isFinite(f.tolerance_mm) || !Number.isFinite(f.area_overlap) ||
      !Number.isInteger(f.formed_courses) || !Number.isInteger(f.worst_course)) {
    throw new Error("The engine returned incomplete 2D outline fidelity or stitch geometry.");
  }
  let parsedDoc = null;
  let outlineName = outlineContext?.name || "outline_panel.knit.json";
  let parsedAgeClass = null;
  try {
    parsedDoc = JSON.parse(res.pattern_json);
    if (typeof parsedDoc?.name === "string" && parsedDoc.name.trim()) {
      outlineName = parsedDoc.name.trim();
    }
    if (["calibration_swatch_only", "infant_under3", "child3_to14", "adult"].includes(parsedDoc?.wearer_age_class)) {
      parsedAgeClass = parsedDoc.wearer_age_class;
    }
  } catch {
    parsedDoc = null;
  }
  const hasSvgFlattening = Boolean(outlineContext?.used_svg_path) ||
    res.flattened_outline_mm !== undefined ||
    res.svg_flattening_max_error_mm !== undefined;
  let flattenedPoints = null;
  let svgFlatteningErrorMm = null;
  if (hasSvgFlattening) {
    const validFlattened = Array.isArray(res.flattened_outline_mm) &&
      res.flattened_outline_mm.length >= 3 &&
      res.flattened_outline_mm.every((pt) =>
        Array.isArray(pt) && pt.length === 2 && Number.isFinite(pt[0]) && Number.isFinite(pt[1]));
    if (!validFlattened || !Number.isFinite(res.svg_flattening_max_error_mm) || res.svg_flattening_max_error_mm <= 0) {
      throw new Error("The engine returned incomplete SVG flattening geometry.");
    }
    flattenedPoints = res.flattened_outline_mm;
    svgFlatteningErrorMm = res.svg_flattening_max_error_mm;
  }
  const points = flattenedPoints ||
    (Array.isArray(outlineContext?.outline_mm) && outlineContext.outline_mm.length >= 3
      ? outlineContext.outline_mm
      : []);
  const overlaySvg = buildOutlineOverlaySvg(points, f, parsedDoc);
  renderSvg(document.getElementById("outlineSvgBox"), overlaySvg);

  const dl = document.getElementById("outlineDownloads");
  makeDownload(dl, "outline_panel.knit.json", res.pattern_json, "application/json");
  makeDownload(dl, "outline_fidelity.json", JSON.stringify(f, null, 2) + "\n", "application/json");
  makeDownload(dl, "outline_overlay.svg", overlaySvg, "image/svg+xml");
  if (flattenedPoints) {
    makeDownload(dl, "outline_flattened.json", JSON.stringify(flattenedPoints, null, 2) + "\n", "application/json");
  }
  if (res.texture_report) {
    makeDownload(dl, "outline_texture_report.json", JSON.stringify(res.texture_report, null, 2) + "\n", "application/json");
  }

  const tr = res.texture_report;
  const floatParts = [];
  if (Number.isFinite(tr?.max_float_mm) && tr.max_float_mm > 0) {
    floatParts.push(`max float ${tr.max_float_mm.toFixed(1)} mm`);
  }
  if (Number.isInteger(tr?.trapped_float_cells) && tr.trapped_float_cells > 0) {
    floatParts.push(`${tr.trapped_float_cells} trapped cells`);
  }
  if (Array.isArray(tr?.float_warnings) && tr.float_warnings.length > 0) {
    floatParts.push(`${tr.float_warnings.length} float warning(s)`);
  }
  const textureDetail = tr?.texture_name
    ? ` · texture ${tr.texture_name} (${tr.modified_stitches} stitches modified${floatParts.length ? `, ${floatParts.join(", ")}` : ""})`
    : "";
  const svgDetail = svgFlatteningErrorMm !== null
    ? ` · SVG flattening <= ${svgFlatteningErrorMm.toFixed(2)} mm (${flattenedPoints.length} vertices)`
    : "";
  document.getElementById("outlineSummary").textContent =
    `Drafted ${res.stitch_count} stitches across ${f.formed_courses} formed courses for ${outlineName} · max edge error ${f.max_edge_error_mm.toFixed(2)} mm (tolerance ${f.tolerance_mm.toFixed(2)} mm, worst course ${f.worst_course}) · overlap ${(100 * f.area_overlap).toFixed(1)}% · ${f.decreases ?? 0} decreases · ${f.cast_on_increases ?? 0} edge cast-ons · ${f.held_loops ?? 0} held loops${svgDetail}${textureDetail} · doc SHA-256 ${res.doc_sha256.slice(0, 12)}… · fit_claimed=${res.fit_claimed} · hardware_execution_authorized=${res.hardware_execution_authorized}`;

  const worstRow = f.rows.find((row) => row.course === f.worst_course) || null;
  const summaryPayload = {
    doc_sha256: res.doc_sha256,
    stitch_count: res.stitch_count,
    ...(svgFlatteningErrorMm !== null
      ? { svg_flattening_max_error_mm: svgFlatteningErrorMm, flattened_vertex_count: flattenedPoints.length }
      : {}),
    fidelity: {
      formed_courses: f.formed_courses,
      max_wales: f.max_wales,
      wale_pitch_mm: f.wale_pitch_mm,
      course_height_mm: f.course_height_mm,
      max_edge_error_mm: f.max_edge_error_mm,
      mean_edge_error_mm: f.mean_edge_error_mm,
      worst_course: f.worst_course,
      worst_course_row: worstRow,
      height_residual_mm: f.height_residual_mm,
      area_overlap: f.area_overlap,
      tolerance_mm: f.tolerance_mm,
      decreases: f.decreases,
      cast_on_increases: f.cast_on_increases,
      held_loops: f.held_loops,
      held_courses: f.held_courses,
      row_count: f.rows.length,
    },
    metadata: res.metadata || {},
    ...(res.texture_report ? { texture_report: res.texture_report } : {}),
    fit_claimed: res.fit_claimed,
    hardware_execution_authorized: res.hardware_execution_authorized,
  };
  document.getElementById("outlinePre").textContent = JSON.stringify(summaryPayload, null, 2);

  latestOutlineKnit = {
    pattern_json: res.pattern_json,
    pattern_sha256: res.doc_sha256,
    pattern_name: outlineName,
    wearer_age_class: parsedAgeClass,
    machine: outlineContext?.machine || null,
    source_section: "Section 2b",
  };
  useOutlineForExportBtn.disabled = false;
  useOutlineForDrapeBtn.disabled = false;
  useOutlineForDyeBtn.disabled = false;
  useOutlineForInspectBtn.disabled = false;
  document.getElementById("outlineOut").hidden = false;
}

function renderPullover(res) {
  clearPulloverResult();
  for (const flag of ["machine_executable", "hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res[flag] !== false) {
      throw new Error("This engine returned an unqualified pullover claim. Rebuild and reload the current WASM bundle.");
    }
  }
  if (typeof res.archive_base64 !== "string" || !res.archive_base64 || !Array.isArray(res.files)) {
    throw new Error("The engine returned an incomplete four-piece pullover archive.");
  }
  const archive = decodeBase64Bytes(res.archive_base64);
  if (archive.length < 22) throw new Error("The engine returned an incomplete pullover ZIP archive.");
  const pieceCount = res.pieces && typeof res.pieces === "object" ? Object.keys(res.pieces).length : 0;
  document.getElementById("pulloverSummary").textContent =
    `${res.machine} · ${pieceCount} pieces · ${res.seam_count ?? 0} checked seams · ${res.files.length} files · ${res.assembly || "four separate pieces joined manually"} · hardware execution authorized: false · physical knitting validated: false · fit claimed: false`;
  const refusals = res.backend_export_refusals && Object.keys(res.backend_export_refusals).length > 0
    ? `=== Backend Conversion Notices ===\n${JSON.stringify(res.backend_export_refusals, null, 2)}\n\n`
    : "";
  document.getElementById("pulloverPre").textContent =
    refusals +
    `ZIP SHA-256: ${res.archive_sha256}\n\n=== Openings & Residuals (mm) ===\n` +
    JSON.stringify({ openings: res.openings, residuals_mm: res.residuals_mm }, null, 2) +
    "\n\n=== Files (uncompressed bytes and SHA-256) ===\n" +
    res.files.map((file) => `${file.name}\n  ${file.bytes} bytes · ${file.sha256}`).join("\n") +
    "\n\n=== Piece Certificates ===\n" +
    JSON.stringify(res.pieces, null, 2);
  makeDownload(document.getElementById("pulloverDownloads"), "knit-pullover.zip", archive, "application/zip");
  document.getElementById("pulloverOut").hidden = false;
}

function renderBodyEvidence(source) {
  document.getElementById("exportBodyBasis").textContent =
    `Sizing uses ${source.body_values_basis}. The checks below assess the original measurements independently of the draft.`;
  for (const [part, check] of Object.entries(source.measurement_readiness)) {
    const block = document.createElement("div");
    if (check.blocking.length) block.className = "warning";
    const title = document.createElement("strong");
    title.textContent = `${part.replaceAll("_", " ")} · ${check.status}` +
      (check.blocking.length ? ` · Check ${check.blocking.join(", ")}` : "");
    block.append(title);
    const notes = check.note ? [check.note, ...(check.for_real_child || [])] : [];
    for (const message of [...notes, ...check.advisories, ...check.remeasure_request]) {
      const line = document.createElement("p");
      line.textContent = message;
      block.append(line);
    }
    document.getElementById("exportReadiness").append(block);
  }
  const comparisons = source.measurement_comparisons || [];
  document.getElementById("exportComparisons").hidden = comparisons.length === 0;
  for (const item of comparisons) {
    const row = document.createElement("tr");
    for (const value of [item.name, item.body_mm, item.target_mm, item.residual_mm]) {
      const cell = document.createElement("td");
      cell.textContent = Number.isFinite(value) ? value.toFixed(3) : value ?? "Unavailable";
      row.append(cell);
    }
    document.getElementById("exportComparisonRows").append(row);
  }
  document.getElementById("exportBodyEvidence").hidden = false;
}

function renderExport(res, exportContext) {
  clearExportResult();
  for (const flag of ["machine_executable", "hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res[flag] !== false) {
      throw new Error("This engine returned an unqualified export claim. Rebuild and reload the current WASM bundle.");
    }
  }
  if (typeof res.archive_base64 !== "string" || !res.archive_base64 || !Array.isArray(res.files)) {
    throw new Error("The engine returned an incomplete saved-pattern export.");
  }
  const kcodeFile = res.files.find((file) => file.name === "program.kc");
  if (kcodeFile && (res.kcode_verification?.schema !== "ftx-kniterate-readback/1" ||
      res.kcode_verification.hardware_execution_authorized !== false ||
      res.kcode_verification.program_sha256 !== res.cert?.program_sha256 ||
      res.kcode_verification.kc_sha256 !== kcodeFile.sha256 ||
      res.kcode_verification.takedown?.kc_sha256 !== kcodeFile.sha256 ||
      res.kcode_verification.takedown.physical_takedown_calibrated !== false ||
      res.kcode_verification.takedown.machine_sha256 !== res.cert?.machine_sha256 ||
      !res.files.some((file) => file.name === "kcode_verification.json"))) {
    throw new Error("The KCode archive lacks a matching source-bound read-back verification.");
  }
  const archive = decodeBase64Bytes(res.archive_base64);
  if (archive.length < 22) throw new Error("The engine returned an incomplete ZIP archive.");
  if (res.body_source) renderBodyEvidence(res.body_source);
  const conversionNotice = res.backend_export_refusal
    ? `Machine conversion required [${res.backend_export_refusal.code}]: ${res.backend_export_refusal.message}\n${(res.backend_export_refusal.repairs || []).join("\n")}\n\n`
    : "";
  document.getElementById("exportSummary").textContent =
    `${res.machine} · ${res.files.length} files · pattern SHA-256 ${res.pattern_sha256} · KCode read-back verified: ${Boolean(kcodeFile)} · hardware execution authorized: false · physical knitting validated: false · fit claimed: false`;
  document.getElementById("exportPre").textContent = conversionNotice +
    (res.shape ? "=== Shape geometry and gauge residuals ===\n" + JSON.stringify(res.shape, null, 2) + "\n\n" : "") +
    (res.drafting ? "=== Body dimensions and garment ease ===\n" + JSON.stringify(res.drafting, null, 2) + "\n\n" : "") +
    `ZIP SHA-256: ${res.archive_sha256}\n\n=== Files (uncompressed bytes and SHA-256) ===\n` +
    res.files.map((file) => `${file.name}\n  ${file.bytes} bytes · ${file.sha256}`).join("\n") +
    "\n\n=== Virtual machine report ===\n" + JSON.stringify(res.vm_report, null, 2) +
    "\n\n=== Certificate ===\n" + JSON.stringify(res.cert, null, 2);
  makeDownload(document.getElementById("exportDownloads"), "knit-export.zip", archive, "application/zip");
  if (typeof exportContext?.body_design_json === "string") {
    makeDownload(document.getElementById("exportDownloads"), "design.json", exportContext.body_design_json, "application/json");
  }
  const exportedPatternJson = typeof res.pattern_json === "string" && res.pattern_json.trim()
    ? res.pattern_json
    : (typeof exportContext?.saved_pattern_json === "string" && exportContext.saved_pattern_json.trim()
      ? exportContext.saved_pattern_json
      : null);
  if (exportedPatternJson) {
    let patternName = typeof res.garment === "string" && res.garment ? res.garment : "pattern.knit.json";
    let parsedAgeClass = null;
    try {
      const parsedDoc = JSON.parse(exportedPatternJson);
      if (typeof parsedDoc?.name === "string" && parsedDoc.name.trim()) {
        patternName = parsedDoc.name.trim();
      }
      if (["calibration_swatch_only", "infant_under3", "child3_to14", "adult"].includes(parsedDoc?.wearer_age_class)) {
        parsedAgeClass = parsedDoc.wearer_age_class;
      }
    } catch {
      parsedAgeClass = null;
    }
    latestExportedKnit = {
      pattern_json: exportedPatternJson,
      pattern_sha256: typeof res.pattern_sha256 === "string" ? res.pattern_sha256 : "",
      pattern_name: patternName,
      wearer_age_class: parsedAgeClass,
      source_section: "Section 4",
      source_pattern_section: exportContext?.source_pattern_section ?? null,
    };
    useExportedForDrapeBtn.disabled = false;
    useExportedForDyeBtn.disabled = false;
    useExportedForInspectBtn.disabled = false;
  }
  document.getElementById("exportOut").hidden = false;
}

const SURFACE_KIND_RGB = {
  0: [200, 178, 149], // knit
  1: [159, 132, 101], // purl / back-bed rib
  2: [168, 82, 57],   // decrease
  3: [72, 116, 95],   // hem cast-on
  4: [82, 137, 110],  // cast-on increase / gap join
  5: [196, 125, 36],  // held loop
  6: [71, 92, 104],   // bind-off
};
const SURFACE_CONTRAST_RGB = [35, 92, 115];

function surfaceTriangleRgb(tri, kinds, contrast) {
  const contrastVotes = Number(Boolean(contrast[tri[0]])) + Number(Boolean(contrast[tri[1]])) + Number(Boolean(contrast[tri[2]]));
  if (contrastVotes >= 2) return SURFACE_CONTRAST_RGB;
  const k0 = kinds[tri[0]] ?? 0;
  const k1 = kinds[tri[1]] ?? 0;
  const k2 = kinds[tri[2]] ?? 0;
  // mesh_knit_doc places the lower-course parent at tri[0], so upper-course boundary/shaping
  // vertices (bind-off, held neckline loops, decreases, widening cast-ons/splits) sit at tri[1]/tri[2].
  if (k1 === 6 || k2 === 6 || k0 === 6) return SURFACE_KIND_RGB[6];
  if (k1 === 5 || k2 === 5 || k0 === 5) return SURFACE_KIND_RGB[5];
  if (k1 === 2 || k2 === 2) return SURFACE_KIND_RGB[2];
  if (k1 === 4 || k2 === 4) return SURFACE_KIND_RGB[4];
  if (k0 === 3) return SURFACE_KIND_RGB[3];
  const purlVotes = Number(k0 === 1) + Number(k1 === 1) + Number(k2 === 1);
  if (purlVotes >= 2) return SURFACE_KIND_RGB[1];
  return SURFACE_KIND_RGB[0];
}

function drawSurfaceMesh() {
  if (!surfaceMesh) return;
  const canvas = document.getElementById("surfaceCanvas");
  const ctx = canvas.getContext("2d");
  const yaw = Number(document.getElementById("surfaceView").value) * Math.PI / 180;
  const tilt = Number(document.getElementById("surfaceTilt").value) * Math.PI / 180;
  const showBoundary = Boolean(document.getElementById("surfaceBoundary").checked);
  const cy = Math.cos(yaw), sy = Math.sin(yaw);
  const ct = Math.cos(tilt), st = Math.sin(tilt);
  const project = ([x, y, z]) => {
    const xr = cy * x + sy * y;
    const yr = -sy * x + cy * y;
    const zr = ct * z - st * yr;
    const depth = st * z + ct * yr;
    return [xr, zr, depth];
  };
  const projected = surfaceMesh.positions_m.map(project);
  let xmin = Infinity, xmax = -Infinity, zmin = Infinity, zmax = -Infinity;
  for (const [x, z] of projected) {
    if (x < xmin) xmin = x;
    if (x > xmax) xmax = x;
    if (z < zmin) zmin = z;
    if (z > zmax) zmax = z;
  }
  const scale = Math.min(
    (canvas.width - 56) / Math.max(xmax - xmin, 0.001),
    (canvas.height - 56) / Math.max(zmax - zmin, 0.001),
  );
  const cx = (xmin + xmax) / 2;
  const cz = (zmin + zmax) / 2;
  const screen = ([x, z]) => [canvas.width / 2 + (x - cx) * scale, canvas.height / 2 - (z - cz) * scale];
  const kinds = surfaceMesh.kinds || [];
  const contrast = surfaceMesh.contrast || [];
  const faces = [];
  for (const tri of surfaceMesh.triangles) {
    const p = [projected[tri[0]], projected[tri[1]], projected[tri[2]]];
    const rgb = surfaceTriangleRgb(tri, kinds, contrast);
    faces.push({ p, depth: (p[0][2] + p[1][2] + p[2][2]) / 3, rgb });
  }
  faces.sort((a, b) => b.depth - a.depth);
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  for (const { p, rgb } of faces) {
    const a = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    const b = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    const nx = a[1] * b[2] - a[2] * b[1];
    const ny = a[2] * b[0] - a[0] * b[2];
    const nz = a[0] * b[1] - a[1] * b[0];
    const mag = Math.hypot(nx, ny, nz);
    const light = mag > 0 ? 0.52 + 0.48 * Math.abs(nz) / mag : 0.78;
    ctx.fillStyle = `rgb(${Math.round(rgb[0] * light)},${Math.round(rgb[1] * light)},${Math.round(rgb[2] * light)})`;
    ctx.beginPath();
    const s0 = screen(p[0]), s1 = screen(p[1]), s2 = screen(p[2]);
    ctx.moveTo(s0[0], s0[1]);
    ctx.lineTo(s1[0], s1[1]);
    ctx.lineTo(s2[0], s2[1]);
    ctx.closePath();
    ctx.fill();
  }
  if (showBoundary && Array.isArray(surfaceMesh.boundary_loops)) {
    ctx.strokeStyle = "#9f3b26";
    ctx.lineWidth = 2;
    for (const loop of surfaceMesh.boundary_loops) {
      if (!Array.isArray(loop) || loop.length < 2) continue;
      ctx.beginPath();
      loop.forEach((idx, i) => {
        const [x, y] = screen(projected[idx]);
        if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      });
      ctx.closePath();
      ctx.stroke();
    }
  }
  document.getElementById("surfaceLegend").textContent =
    `${surfaceMesh.topology} (${surfaceMesh.placement}) · ${surfaceMesh.boundary_loop_count} open boundary ${surfaceMesh.boundary_loop_count === 1 ? "loop" : "loops"} · metres`;
}

function renderSurface(res, resultJson) {
  clearSurfaceResult();
  if (!res || res.schema !== "ftx-knit-surface/1") {
    throw new Error("The engine returned an unexpected knit surface schema.");
  }
  for (const flag of ["hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res[flag] !== false) throw new Error("The engine returned an unsupported knit surface claim.");
  }
  const positions = res.positions_m;
  const triangles = res.triangles;
  const validPos = Array.isArray(positions) && positions.length > 0 && positions.every((p) =>
    Array.isArray(p) && p.length === 3 && p.every(Number.isFinite));
  const validTris = Array.isArray(triangles) && triangles.length > 0 && triangles.every((t) =>
    Array.isArray(t) && t.length === 3 && t.every((idx) => Number.isInteger(idx) && idx >= 0 && idx < positions.length));
  const validLoops = Array.isArray(res.boundary_loops) && res.boundary_loops.every((loop) =>
    Array.isArray(loop) && loop.every((idx) => Number.isInteger(idx) && idx >= 0 && idx < positions.length));
  const validMeta = typeof res.topology === "string" && typeof res.placement === "string" &&
    res.vertex_count === positions.length &&
    res.triangle_count === triangles.length &&
    res.boundary_loop_count === res.boundary_loops.length &&
    Array.isArray(res.kinds) && res.kinds.length === positions.length &&
    Array.isArray(res.contrast) && res.contrast.length === positions.length;
  if (!validPos || !validTris || !validLoops || !validMeta) {
    throw new Error("The engine returned incomplete 3D knit surface geometry.");
  }
  surfaceMesh = res;
  const areaCm2 = Number.isFinite(res.area_m2) ? (res.area_m2 * 1e4).toFixed(1) : "?";
  const pitchMm = Number.isFinite(res.wale_pitch_m) ? (res.wale_pitch_m * 1000).toFixed(2) : "?";
  const heightMm = Number.isFinite(res.course_height_m) ? (res.course_height_m * 1000).toFixed(2) : "?";
  document.getElementById("surfaceSummary").textContent =
    `${res.pattern_name || "pattern"} · ${res.vertex_count} stitch centres · ${res.triangle_count} triangles · ${res.boundary_loop_count} open boundary ${res.boundary_loop_count === 1 ? "loop" : "loops"} · ${areaCm2} cm² intrinsic area · ${pitchMm} × ${heightMm} mm blocked gauge cell · rest mesh only (not draped or fitted).`;
  const summaryReceipt = {
    schema: res.schema,
    pattern_name: res.pattern_name,
    pattern_sha256: res.pattern_sha256,
    topology: res.topology,
    placement: res.placement,
    course_growth_upward: res.course_growth_upward,
    course_range: res.course_range,
    wale_range: res.wale_range,
    wale_pitch_m: res.wale_pitch_m,
    course_height_m: res.course_height_m,
    vertex_count: res.vertex_count,
    triangle_count: res.triangle_count,
    boundary_loop_count: res.boundary_loop_count,
    area_m2: res.area_m2,
    scope: res.scope,
    hardware_execution_authorized: res.hardware_execution_authorized,
    physical_knitting_validated: res.physical_knitting_validated,
    fit_claimed: res.fit_claimed,
  };
  document.getElementById("surfacePre").textContent = JSON.stringify(summaryReceipt, null, 2);
  const downloads = document.getElementById("surfaceDownloads");
  makeDownload(downloads, "surface.json", typeof resultJson === "string" && resultJson ? resultJson : JSON.stringify(res), "application/json");
  document.getElementById("surfaceOut").hidden = false;
  drawSurfaceMesh();
}

function drawDrapeMesh() {
  if (!drapeMesh) return;
  const frame = Number(document.getElementById("drapeFrame").value);
  const positions = drapeMesh.garment.frames_m[frame];
  if (!positions) return;
  const canvas = document.getElementById("drapeCanvas");
  const ctx = canvas.getContext("2d");
  const angle = Number(document.getElementById("drapeView").value) * Math.PI / 180;
  const cosine = Math.cos(angle);
  const sine = Math.sin(angle);
  const project = ([x, y, z]) => [cosine * x + sine * y, z, -sine * x + cosine * y];
  const body = drapeMesh.body.vertices_m.map(project);
  const garment = positions.map(project);
  let xmin = Infinity, xmax = -Infinity, zmin = Infinity, zmax = -Infinity;
  for (const points of [body, garment]) {
    for (const [x, z] of points) {
      xmin = Math.min(xmin, x); xmax = Math.max(xmax, x);
      zmin = Math.min(zmin, z); zmax = Math.max(zmax, z);
    }
  }
  const scale = Math.min((canvas.width - 48) / Math.max(xmax - xmin, 0.001),
    (canvas.height - 48) / Math.max(zmax - zmin, 0.001));
  const screen = ([x, z]) => [canvas.width / 2 + (x - (xmin + xmax) / 2) * scale,
    canvas.height / 2 - (z - (zmin + zmax) / 2) * scale];
  const faces = [];
  for (const [points, triangles, isGarment] of [
    [body, drapeMesh.body.triangles, false],
    [garment, drapeMesh.garment.triangles, true],
  ]) {
    for (const triangle of triangles) {
      const p = triangle.map((id) => points[id]);
      faces.push({ p, depth: (p[0][2] + p[1][2] + p[2][2]) / 3, isGarment });
    }
  }
  faces.sort((a, b) => b.depth - a.depth);
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  for (const { p, isGarment } of faces) {
    const a = p[1].map((x, i) => x - p[0][i]);
    const b = p[2].map((x, i) => x - p[0][i]);
    const normal = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const magnitude = Math.hypot(...normal);
    const light = magnitude > 0 ? 0.45 + 0.55 * Math.abs(normal[2]) / magnitude : 0.7;
    const color = isGarment ? [43, 137, 195] : [205, 209, 216];
    ctx.fillStyle = `rgb(${color.map((channel) => Math.round(channel * light)).join(",")})`;
    ctx.beginPath();
    p.forEach((point, i) => {
      const [x, y] = screen(point);
      if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    });
    ctx.closePath();
    ctx.fill();
  }
  document.getElementById("drapeFrameLabel").textContent =
    `State ${frame} of ${drapeMesh.garment.frames_m.length - 1} · blue: knit surface · gray: body · metres`;
}

function renderDrape(res, drapeContext) {
  clearDrapeResult();
  for (const flag of ["hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res[flag] !== false) throw new Error("The engine returned an unsupported drape claim.");
  }
  if (typeof res.report_json !== "string" || typeof res.receipt_json !== "string" ||
      typeof res.archive_base64 !== "string" || !Array.isArray(res.files)) {
    throw new Error("The engine omitted the source-bound drape artifacts.");
  }
  const mesh = res.mesh;
  const validPoints = (points) => Array.isArray(points) && points.length > 0 && points.every((p) =>
    Array.isArray(p) && p.length === 3 && p.every(Number.isFinite));
  const validTriangles = (triangles, count) => Array.isArray(triangles) && triangles.length > 0 &&
    triangles.every((t) => Array.isArray(t) && t.length === 3 &&
      t.every((index) => Number.isInteger(index) && index >= 0 && index < count));
  const frames = mesh?.garment?.frames_m;
  if (!validPoints(mesh?.body?.vertices_m) || !Array.isArray(frames) || frames.length === 0 ||
      !frames.every((points) => validPoints(points) && points.length === frames[0].length) ||
      !validTriangles(mesh.body.triangles, mesh.body.vertices_m.length) ||
      !validTriangles(mesh.garment.triangles, frames[0].length)) {
    throw new Error("The engine returned incomplete drape geometry.");
  }
  const archive = decodeBase64Bytes(res.archive_base64);
  if (archive.length < 22) throw new Error("The engine returned an incomplete drape ZIP.");
  const report = res.report || JSON.parse(res.report_json);
  const reqSettings = drapeContext?.requested_settings || null;
  const requestedAdaptiveBarrier = reqSettings
    ? Boolean(reqSettings.adaptive_barrier)
    : Boolean(document.getElementById("drapeAdaptiveBarrier").checked);
  const requestedTimeSubdivision = reqSettings
    ? reqSettings.time_subdivision === true
    : Boolean(document.getElementById("drapeTimeSubdivision").checked);
  if (reqSettings?.newton_strategy &&
      report.settings?.newton_strategy?.kind !== reqSettings.newton_strategy.kind) {
    throw new Error("This engine omitted the requested Newton strategy. Rebuild and reload the current WASM bundle.");
  }
  if (reqSettings?.integrator &&
      (report.settings?.integrator?.kind !== reqSettings.integrator.kind ||
       (reqSettings.integrator.kind === "generalized_alpha" &&
        report.settings?.integrator?.rho_inf !== reqSettings.integrator.rho_inf))) {
    throw new Error("This engine omitted the requested time integrator. Rebuild and reload the current WASM bundle.");
  }
  if (reqSettings?.bending_model &&
      report.settings?.bending_model !== reqSettings.bending_model) {
    throw new Error("This engine omitted the requested bending model. Rebuild and reload the current WASM bundle.");
  }
  if (reqSettings?.damping) {
    const rd = report.settings?.damping;
    if (!rd || typeof rd !== "object" ||
        (reqSettings.damping.air_drag && (!rd.air_drag || typeof rd.air_drag !== "object")) ||
        (reqSettings.damping.rayleigh_membrane_s > 0 && rd.rayleigh_membrane_s !== reqSettings.damping.rayleigh_membrane_s) ||
        (reqSettings.damping.rayleigh_bending_s > 0 && rd.rayleigh_bending_s !== reqSettings.damping.rayleigh_bending_s)) {
      throw new Error("This engine omitted the requested damping settings. Rebuild and reload the current WASM bundle.");
    }
  }
  if (requestedAdaptiveBarrier &&
      (!report.settings?.adaptive_barrier || typeof report.settings.adaptive_barrier !== "object")) {
    throw new Error("This engine omitted the requested adaptive IPC barrier policy. Rebuild and reload the current WASM bundle.");
  }
  if (requestedTimeSubdivision && report.settings?.time_subdivision !== true) {
    throw new Error("This engine omitted the requested automatic step halving setting. Rebuild and reload the current WASM bundle.");
  }
  const requestedPatch = document.getElementById("drapePatch").value;
  const requestedRung1 = document.getElementById("drapePatchRung1").value;
  const patchAudit = report.patch_audit;
  if (requestedPatch && (patchAudit === undefined || patchAudit === null)) {
    throw new Error("This engine omitted the requested continuum patch audit. Rebuild and reload the current WASM bundle.");
  }
  if (patchAudit !== undefined && patchAudit !== null) {
    if (typeof patchAudit !== "object" ||
        patchAudit.hardware_execution_authorized !== false ||
        patchAudit.physical_knitting_validated !== false ||
        patchAudit.fit_claimed !== false) {
      throw new Error("The engine returned an unsupported continuum patch audit claim.");
    }
    if (requestedPatch && patchAudit.zone !== requestedPatch) {
      throw new Error("The engine returned a continuum patch audit for a different zone than requested.");
    }
    if (typeof res.patch_audit_json !== "string" || !res.patch_audit_json.trim()) {
      throw new Error("This engine omitted the Rust-generated continuum patch audit JSON. Rebuild and reload the current WASM bundle.");
    }
    let parsedPatch;
    try {
      parsedPatch = JSON.parse(res.patch_audit_json);
    } catch {
      throw new Error("The engine returned malformed continuum patch audit JSON.");
    }
    if (!parsedPatch || typeof parsedPatch !== "object" ||
        parsedPatch.zone !== patchAudit.zone ||
        parsedPatch.hardware_execution_authorized !== false ||
        parsedPatch.physical_knitting_validated !== false ||
        parsedPatch.fit_claimed !== false) {
      throw new Error("The engine returned an inconsistent or unsupported continuum patch audit JSON artifact.");
    }
  }
  const rung1 = report.patch_audit_rung1;
  if (requestedRung1 && (rung1 === undefined || rung1 === null)) {
    throw new Error("This engine omitted the requested Rung-1 patch audit. Rebuild and reload the current WASM bundle.");
  }
  if (rung1 !== undefined && rung1 !== null) {
    if (typeof rung1 !== "object" ||
        rung1.hardware_execution_authorized !== false ||
        rung1.physical_knitting_validated !== false ||
        rung1.fit_claimed !== false) {
      throw new Error("The engine returned an unsupported Rung-1 patch audit claim.");
    }
    if (requestedRung1 && rung1.zone_id !== requestedRung1) {
      throw new Error("The engine returned a Rung-1 patch audit for a different zone than requested.");
    }
    if (typeof res.patch_audit_rung1_json !== "string" || !res.patch_audit_rung1_json.trim()) {
      throw new Error("This engine omitted the Rust-generated Rung-1 patch audit JSON. Rebuild and reload the current WASM bundle.");
    }
    let parsedRung1;
    try {
      parsedRung1 = JSON.parse(res.patch_audit_rung1_json);
    } catch {
      throw new Error("The engine returned malformed Rung-1 patch audit JSON.");
    }
    if (!parsedRung1 || typeof parsedRung1 !== "object" ||
        parsedRung1.zone_id !== rung1.zone_id ||
        parsedRung1.hardware_execution_authorized !== false ||
        parsedRung1.physical_knitting_validated !== false ||
        parsedRung1.fit_claimed !== false) {
      throw new Error("The engine returned an inconsistent or unsupported Rung-1 patch audit JSON artifact.");
    }
  }
  drapeMesh = mesh;
  const frameInput = document.getElementById("drapeFrame");
  frameInput.max = String(frames.length - 1);
  frameInput.value = String(frames.length - 1);
  const rung1Summary = rung1
    ? ` · Rung-1 zoom (${rung1.zone_id || "unknown"}): evidence=${rung1.evidence || "unknown"}`
    : "";
  const solverTags = [];
  if (report.settings?.newton_strategy?.kind && report.settings.newton_strategy.kind !== "projected_newton") {
    const ns = report.settings.newton_strategy;
    solverTags.push(ns.kind === "nedo"
      ? `nedo(${ns.polish || "projected_newton"}, k=${ns.iterations ?? "?"})`
      : ns.kind);
  }
  if (report.settings?.integrator?.kind && report.settings.integrator.kind !== "implicit_euler") {
    const rho = Number.isFinite(report.settings.integrator.rho_inf)
      ? `(rho_inf=${report.settings.integrator.rho_inf})`
      : "";
    solverTags.push(`${report.settings.integrator.kind}${rho}`);
  }
  if (report.settings?.bending_model && report.settings.bending_model !== "quadratic") {
    solverTags.push(report.settings.bending_model);
  }
  if (report.settings?.damping && typeof report.settings.damping === "object") {
    solverTags.push("damping");
  }
  if (report.settings?.adaptive_barrier) solverTags.push("adaptive_barrier");
  if (report.settings?.time_subdivision === true) solverTags.push("time_subdivision");
  const solverSuffix = solverTags.length ? ` · solver=${solverTags.join("+")}` : "";
  const nedoNum = report.numerical?.nedo;
  const fixedBudgetNote = nedoNum && Number(nedoNum.fixed_budget_steps) > 0
    ? ` · ${nedoNum.no_claim || "fixed-budget neural rollout (not Newton-tolerance equilibrium)"}`
    : "";
  document.getElementById("drapeSummary").textContent =
    `${frames[0].length} stitch-surface vertices · ${mesh.garment.triangles.length} triangles · ${frames.length} retained states · settled: ${report.settled === true} · flags: ${(report.gating || []).join(", ") || "none reported"}${solverSuffix}${fixedBudgetNote}${rung1Summary} · physical knitting and wearer fit remain unqualified.`;
  document.getElementById("drapePre").textContent = res.report_json;
  const downloads = document.getElementById("drapeDownloads");
  makeDownload(downloads, "knit-drape.zip", archive, "application/zip");
  makeDownload(downloads, "sim_report.json", res.report_json, "application/json");
  makeDownload(downloads, "knit_drape_receipt.json", res.receipt_json, "application/json");
  if (patchAudit) {
    makeDownload(downloads, "patch_audit.json", res.patch_audit_json, "application/json");
  }
  if (rung1) {
    makeDownload(downloads, "patch_audit_rung1.json", res.patch_audit_rung1_json, "application/json");
  }
  if (typeof drapeContext?.pattern_json === "string" && drapeContext.pattern_json.trim() &&
      typeof res.receipt_json === "string" && res.receipt_json.trim()) {
    let parsedAgeClass = null;
    try {
      const parsedDoc = JSON.parse(drapeContext.pattern_json);
      if (["calibration_swatch_only", "infant_under3", "child3_to14", "adult"].includes(parsedDoc?.wearer_age_class)) {
        parsedAgeClass = parsedDoc.wearer_age_class;
      }
    } catch {
      parsedAgeClass = null;
    }
    latestDrapedKnit = {
      pattern_json: drapeContext.pattern_json,
      receipt_json: res.receipt_json,
      pattern_sha256: typeof report.pattern_sha256 === "string" ? report.pattern_sha256 : "",
      pattern_name: typeof report.pattern_name === "string" && report.pattern_name ? report.pattern_name : "pattern.knit.json",
      wearer_age_class: parsedAgeClass,
      source_section: "Section 5",
      source_pattern_section: drapeContext?.source_pattern_section ?? null,
    };
    useDrapedForDyeBtn.disabled = false;
    useDrapedForExportBtn.disabled = false;
  }
  document.getElementById("drapeOut").hidden = false;
  drawDrapeMesh();
}

function renderDye(res, targetPixels, targetW, targetH, targetMeta) {
  clearDyeResult();
  if (res.hardware_execution_authorized !== false ||
      res.physical_dyeing_validated !== false ||
      res.fit_claimed === true) {
    throw new Error("The engine returned an unsupported dye claim. Rebuild and reload the current WASM bundle.");
  }
  if (typeof res.program_json !== "string" || !res.program_json.trim()) {
    throw new Error("This engine omitted the Rust-generated dye program JSON. Rebuild and reload the current WASM bundle.");
  }
  if ((res.uncertainty_receipt || res.uncertainty_receipt_json) &&
      (typeof res.uncertainty_receipt_json !== "string" || !res.uncertainty_receipt_json.trim())) {
    throw new Error("This engine omitted the Rust-generated dye uncertainty receipt JSON. Rebuild and reload the current WASM bundle.");
  }
  if ((res.cert || res.controller_gcode || res.cert_json) &&
      (typeof res.cert_json !== "string" || !res.cert_json.trim())) {
    throw new Error("This engine omitted the Rust-generated dye certificate JSON. Rebuild and reload the current WASM bundle.");
  }
  if (targetMeta?.expectedTransportTag && res.stage1_transport_model !== targetMeta.expectedTransportTag) {
    throw new Error(
      `The engine returned Stage-1 transport '${res.stage1_transport_model || "missing"}' instead of requested '${targetMeta.expectedTransportTag}'. Rebuild and reload the current WASM bundle.`,
    );
  }
  if (targetMeta?.expectKnitPattern && !/^[a-f0-9]{64}$/.test(res.knit_pattern_sha256 || "")) {
    throw new Error("This engine ignored the supplied KnitDoc pattern. Rebuild and reload the current WASM bundle.");
  }
  if (targetMeta?.expectDrapeReceipt &&
      (!Number.isFinite(res.aspect_ratio_stretch_bound) || res.aspect_ratio_stretch_bound < 1.0)) {
    throw new Error("This engine omitted the draped stretch bound for the supplied receipt. Rebuild and reload the current WASM bundle.");
  }
  if (targetMeta?.expectRegime3Intake &&
      (!Number.isInteger(res.regime3_intake_events) || res.regime3_intake_events <= 0)) {
    throw new Error("This engine omitted the Regime 3 inline dancer intake timeline. Rebuild and reload the current WASM bundle.");
  }
  if (targetMeta?.expectTargetImage && (
      !/^[a-f0-9]{64}$/.test(res.target_image_sha256 || "") ||
      !Array.isArray(res.target_preview_grid) ||
      res.target_preview_grid.length !== 2 ||
      !Number.isInteger(res.target_preview_grid[0]) || res.target_preview_grid[0] <= 0 ||
      !Number.isInteger(res.target_preview_grid[1]) || res.target_preview_grid[1] <= 0 ||
      !Array.isArray(res.target_preview_srgb) ||
      res.target_preview_srgb.length !== res.target_preview_grid[0] * res.target_preview_grid[1])) {
    throw new Error("This engine ignored the uploaded target motif image. Rebuild and reload the current WASM bundle.");
  }
  if (!Array.isArray(res.grid) || res.grid.length !== 2 ||
      !Number.isInteger(res.grid[0]) || res.grid[0] <= 0 ||
      !Number.isInteger(res.grid[1]) || res.grid[1] <= 0 ||
      !Array.isArray(res.predicted_stitch_srgb) ||
      res.predicted_stitch_srgb.length !== res.grid[0] * res.grid[1] ||
      !Number.isFinite(res.delta_e00_p50) ||
      !Number.isFinite(res.delta_e00_p95) ||
      !Number.isFinite(res.gamut_floor_delta_e00)) {
    throw new Error("The engine returned incomplete dye optimizer metrics or stitch predictions.");
  }
  const out = document.getElementById("dyeOut");
  const [courses, wales] = res.grid;
  const receipt = res.uncertainty_receipt;
  const targetImageTag = typeof res.target_image_sha256 === "string" && res.target_image_sha256
    ? `motif=${res.target_image_sha256.slice(0, 12)}…` +
      (Array.isArray(res.target_image_dimensions) && res.target_image_dimensions.length === 2
        ? ` (${res.target_image_dimensions[0]}×${res.target_image_dimensions[1]} px)`
        : "") +
      " · "
    : "";
  const modeTag = typeof res.is_circular === "boolean"
    ? `mode=${res.is_circular ? "circular" : "flatbed"} · `
    : "";
  const opticsTag = typeof res.uses_machine_spectra === "boolean"
    ? `optics=${res.uses_machine_spectra ? "machine_ks" : "synthetic"} · `
    : "";
  const transportTag = typeof res.stage1_transport_model === "string" && res.stage1_transport_model
    ? `transport=${res.stage1_transport_model} · `
    : "";
  const knitPatternTag = typeof res.knit_pattern_sha256 === "string" && res.knit_pattern_sha256
    ? `knit=${res.knit_pattern_sha256.slice(0, 12)}… (${res.mapped_stitches ?? "?"} st` +
      (Number.isFinite(res.aspect_ratio_stretch_bound)
        ? `, stretch=${res.aspect_ratio_stretch_bound.toFixed(2)}×`
        : "") +
      ") · "
    : "";
  const intakeTag = Number.isInteger(res.regime3_intake_events) && res.regime3_intake_events > 0
    ? ` · intake_events=${res.regime3_intake_events}`
    : "";
  const receiptSuffix = receipt
    ? ` · color_fidelity_claimed=${Boolean(receipt.four_claims?.color_fidelity_claimed)}` +
      (Array.isArray(receipt.gating_flags) && receipt.gating_flags.length
        ? ` · flags=${receipt.gating_flags.join(", ")}`
        : "")
    : "";
  document.getElementById("dyeMetrics").textContent =
    `${targetImageTag}${knitPatternTag}${modeTag}${opticsTag}${transportTag}CIEDE2000 p50=${res.delta_e00_p50.toFixed(2)}, p95=${res.delta_e00_p95.toFixed(2)} · gamut floor=${res.gamut_floor_delta_e00.toFixed(2)} · ` +
    `coherent horizon: circular=${res.coherent_horizon_circular_stitches} st / flatbed=${res.coherent_horizon_flatbed_stitches} st · ` +
    `iterations=${res.iterations}${intakeTag}${receiptSuffix}`;

  if (targetMeta?.expectTargetImage) {
    const [previewH, previewW] = res.target_preview_grid;
    drawGridCanvas(document.getElementById("dyeTargetCanvas"), previewW, previewH, res.target_preview_srgb);
  } else {
    drawGridCanvas(document.getElementById("dyeTargetCanvas"), targetW, targetH, targetPixels);
  }
  // Flip courses so course 0 is at the bottom of the knitted fabric canvas
  const flipped = [];
  for (let c = courses - 1; c >= 0; c--) {
    for (let w = 0; w < wales; w++) {
      flipped.push(res.predicted_stitch_srgb[c * wales + w]);
    }
  }
  drawGridCanvas(document.getElementById("dyePredCanvas"), wales, courses, flipped);

  const tbody = document.querySelector("#dyeParetoTable tbody");
  tbody.textContent = "";
  for (const row of res.pareto_regimes || []) {
    const tr = document.createElement("tr");
    const feasibleText = row.feasible
      ? "Yes"
      : row.refusal_reason
        ? `No (${row.refusal_reason})`
        : "No";
    const p95Text = Number.isFinite(row.expected_delta_e00_p95)
      ? row.expected_delta_e00_p95.toFixed(2)
      : "—";
    const dominators = row.fidelity_complexity_dominated_by;
    const standing = Array.isArray(dominators)
      ? (dominators.length ? `Dominated by ${dominators.join(", ")}` : "On frontier")
      : "Unranked";
    const cells = [
      String(row.regime ?? ""),
      feasibleText,
      p95Text,
      String(row.complexity_rank ?? "—"),
      standing,
      String(row.rationale ?? ""),
    ];
    for (const text of cells) {
      const td = document.createElement("td");
      td.textContent = text;
      tr.append(td);
    }
    tbody.append(tr);
  }

  const dl = document.getElementById("dyeDownloads");
  makeDownload(dl, "dye_program.json", res.program_json, "application/json");
  if (typeof res.uncertainty_receipt_json === "string") {
    makeDownload(dl, "dye_uncertainty_receipt.json", res.uncertainty_receipt_json, "application/json");
  }
  if (res.schedule_csv) makeDownload(dl, "dye_schedule.csv", res.schedule_csv, "text/csv");
  if (res.controller_gcode) makeDownload(dl, "dye_controller.gcode", res.controller_gcode, "text/plain");
  if (typeof res.cert_json === "string") makeDownload(dl, "dye_cert.json", res.cert_json, "application/json");

  document.getElementById("dyePre").textContent = res.controller_gcode
    ? `=== Schedule CSV ===\n${res.schedule_csv}\n\n=== G-Code ===\n${res.controller_gcode}`
    : res.controller_export_refusal
      ? `Controller export refused [${res.controller_export_refusal.code || "refused"}]: ${res.controller_export_refusal.message || "hazard check failed"}`
      : "Wearable age classes require an Exp-4 fastness qualification receipt before emitting controller G-code; JSON dye program is ready for review.";
  latestOptimizedDye = {
    program_json: res.program_json,
    uncertainty_receipt_json: typeof res.uncertainty_receipt_json === "string" ? res.uncertainty_receipt_json : null,
    machine: typeof res.machine === "string" && res.machine ? res.machine : (targetMeta?.machinePreset || "piezo-cmyk"),
    machine_preset: targetMeta?.machinePreset || "piezo-cmyk",
    machine_json: targetMeta?.customMachineJson || null,
  };
  useOptimizedDyeBtn.disabled = false;
  out.hidden = false;
}

function renderDyeExport(res) {
  clearDyeExportResult();
  for (const flag of ["hardware_execution_authorized", "physical_dyeing_validated", "fit_claimed"]) {
    if (res[flag] !== false) {
      throw new Error("The engine returned an unsupported dye export claim. Rebuild and reload the current WASM bundle.");
    }
  }
  if (res.zip_name !== "exp4-dye-swatch.zip" && res.zip_name !== "dye-export.zip") {
    throw new Error("The engine returned an unrecognized dye archive name.");
  }
  if (typeof res.archive_base64 !== "string" || !res.archive_base64 || !Array.isArray(res.files) ||
      typeof res.program_json !== "string" || !res.program_json.trim() ||
      typeof res.cert_json !== "string" || !res.cert_json.trim()) {
    throw new Error("The engine returned an incomplete dye artifact archive.");
  }
  const isSwatch = res.zip_name === "exp4-dye-swatch.zip";
  if (isSwatch && (res.not_for_garment_wear !== true ||
      typeof res.qualification_template_json !== "string" || !res.qualification_template_json.trim())) {
    throw new Error("The Exp-4 swatch kit is missing its calibration-only flag or unmeasured qualification template.");
  }
  const archive = decodeBase64Bytes(res.archive_base64);
  if (archive.length < 22) throw new Error("The engine returned an incomplete dye ZIP archive.");
  const dl = document.getElementById("dyeExportDownloads");
  makeDownload(dl, res.zip_name, archive, "application/zip");
  makeDownload(dl, isSwatch ? "exp4_dye_program.json" : "dye_program.json", res.program_json, "application/json");
  makeDownload(dl, isSwatch ? "exp4_cert.json" : "dye_cert.json", res.cert_json, "application/json");
  if (typeof res.qualification_template_json === "string") {
    makeDownload(dl, "qualification_template.json", res.qualification_template_json, "application/json");
  }
  if (typeof res.uncertainty_receipt_json === "string") {
    makeDownload(dl, "dye_uncertainty_receipt.json", res.uncertainty_receipt_json, "application/json");
  }
  document.getElementById("dyeExportSummary").textContent =
    `${res.machine} · ${res.zip_name} · ${res.files.length} files · not_for_garment_wear=${Boolean(res.not_for_garment_wear)} · G-code SHA-256 ${String(res.gcode_sha256 || "").slice(0, 12)}… · hardware execution authorized: false · physical dyeing validated: false · fit claimed: false`;
  document.getElementById("dyeExportPre").textContent =
    `ZIP SHA-256: ${res.archive_sha256}\n\n=== Files (uncompressed bytes and SHA-256) ===\n` +
    res.files.map((file) => `${file.name}\n  ${file.bytes} bytes · ${file.sha256}`).join("\n") +
    "\n\n=== Physical Hazard Report ===\n" +
    JSON.stringify(res.hazards || null, null, 2) +
    "\n\n=== Sealed Dye Certificate ===\n" +
    res.cert_json;
  document.getElementById("dyeExportOut").hidden = false;
}

function renderShell(res) {
  clearShellResult();
  for (const flag of ["hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res[flag] !== false) {
      throw new Error("The engine returned an unsupported anatomical shell claim. Rebuild and reload the current WASM bundle.");
    }
  }
  const validRing = (ring) => ring && typeof ring === "object" &&
    typeof ring.name === "string" && ring.name.length > 0 &&
    typeof ring.is_start === "boolean" &&
    Number.isInteger(ring.vertices) && ring.vertices >= 3 &&
    Number.isFinite(ring.perimeter_m) && ring.perimeter_m > 0;
  if (typeof res.shell_json !== "string" || !res.shell_json.trim() ||
      !/^[a-f0-9]{64}$/.test(res.shell_sha256 || "") ||
      typeof res.source_body_sha256 !== "string" || !res.source_body_sha256.trim() ||
      !Number.isInteger(res.vertices) || res.vertices <= 0 ||
      !Number.isInteger(res.triangles) || res.triangles <= 0 ||
      !Array.isArray(res.boundary_rings) || res.boundary_rings.length < 2 ||
      !res.boundary_rings.every(validRing)) {
    throw new Error("This engine returned an older or incomplete anatomical shell envelope. Rebuild and reload the current WASM bundle.");
  }
  const summaryObj = {
    shell_sha256: res.shell_sha256,
    source_body_sha256: res.source_body_sha256,
    vertices: res.vertices,
    triangles: res.triangles,
    boundary_rings: res.boundary_rings,
    hardware_execution_authorized: false,
    physical_knitting_validated: false,
    fit_claimed: false,
  };
  const ringSummary = res.boundary_rings
    .map((ring) => `${ring.name} (${ring.is_start ? "start" : "end"}, ${(ring.perimeter_m * 1000).toFixed(1)} mm)`)
    .join(", ");
  document.getElementById("shellSummary").textContent =
    `${res.vertices} vertices · ${res.triangles} triangles · ${res.boundary_rings.length} openings (${ringSummary}) · shell SHA-256 ${res.shell_sha256.slice(0, 12)}… · hardware execution authorized: false · physical knitting validated: false · fit claimed: false`;
  document.getElementById("shellPre").textContent = JSON.stringify(summaryObj, null, 2);
  const dl = document.getElementById("shellDownloads");
  makeDownload(dl, "shell.json", res.shell_json, "application/json");
  makeDownload(dl, "shell_summary.json", JSON.stringify(summaryObj, null, 2) + "\n", "application/json");
  latestExtractedShell = {
    shell_json: res.shell_json,
    shell_sha256: res.shell_sha256,
    source_body_sha256: res.source_body_sha256,
    ring_count: res.boundary_rings.length,
  };
  useExtractedShellBtn.disabled = false;
  document.getElementById("shellOut").hidden = false;
}

function renderInspect(res) {
  clearInspectResult();
  const report = res?.report;
  for (const flag of ["hardware_execution_authorized", "physical_knitting_validated", "fit_claimed"]) {
    if (res?.[flag] !== false || report?.[flag] !== false) {
      throw new Error("The engine returned an unsupported pattern inspection claim. Rebuild and reload the current WASM bundle.");
    }
  }
  if (report.schema !== "ftx-knit-inspect/1" || typeof report.name !== "string" ||
      !/^[a-f0-9]{64}$/.test(report.pattern_sha256 || "") ||
      !Number.isSafeInteger(report.total_stitches) || report.total_stitches < 0 ||
      typeof report.dimensions?.finished_dimensions_supported !== "boolean" ||
      typeof report.dimensions.dimension_note !== "string" ||
      !Array.isArray(report.machine_compatibility) || report.machine_compatibility.length === 0 ||
      !Array.isArray(report.yarn_bom?.entries) || typeof res.text !== "string" || !res.text.trim()) {
    throw new Error("This engine returned an incomplete pattern inspection. Rebuild and reload the current WASM bundle.");
  }
  const number = (value, digits = 2) => Number.isFinite(value) ? value.toFixed(digits) : "Unknown";
  const appendRow = (container, values) => {
    const row = document.createElement("tr");
    for (const value of values) {
      const cell = document.createElement("td");
      cell.textContent = String(value);
      row.append(cell);
    }
    container.append(row);
  };
  const machineRows = document.getElementById("inspectMachineRows");
  for (const row of report.machine_compatibility) {
    if (typeof row.machine_id !== "string" || typeof row.machine_name !== "string" ||
        typeof row.hardware_compatible !== "boolean" || !Array.isArray(row.blockers) ||
        !row.blockers.every((s) => typeof s === "string") || !Array.isArray(row.advisories) ||
        !row.advisories.every((s) => typeof s === "string") ||
        (row.estimated_time != null && (row.estimated_time.software_estimate_only !== true ||
          !Number.isFinite(row.estimated_time.total_min) || row.estimated_time.total_min < 0))) {
      throw new Error("The engine returned an incomplete machine inspection row.");
    }
    const notes = [...row.blockers, ...row.advisories.map((note) => `Advisory: ${note}`)];
    if (row.requires_washed_swatch) notes.push("Production admission requires measured washed-swatch evidence.");
    if (row.proprietary_handoff_only) notes.push("Proprietary programming-system handoff only.");
    appendRow(machineRows, [
      `${row.machine_name} (${row.machine_id})`,
      row.hardware_compatible ? "Passed software checks" : "Refused",
      Number.isFinite(row.bed_utilization_pct) ? `${number(row.bed_utilization_pct, 1)}%` : "Unknown",
      row.estimated_time ? `${number(row.estimated_time.total_min)} min (software)` : "Unavailable",
      notes.join("\n") || "No software blockers reported.",
    ]);
  }
  const bom = report.yarn_bom;
  const yarnRows = document.getElementById("inspectYarnRows");
  for (const entry of bom.entries) {
    appendRow(yarnRows, [
      `${entry.carrier_id} / ${entry.yarn_id}`,
      number(entry.estimated_yarn_m), number(entry.length_with_waste_m),
      number(entry.estimated_weight_g), number(entry.estimated_skeins, 0),
      entry.estimate_basis,
    ]);
  }
  document.getElementById("inspectSummary").textContent =
    `${report.name} · ${report.total_stitches} stitches · ${report.dimensions.course_count} formed courses · ${report.machine_compatibility.length} machine profiles · pattern SHA-256 ${report.pattern_sha256} · hardware execution authorized: false · physical knitting validated: false · fit claimed: false`;
  document.getElementById("inspectDimensionNote").textContent =
    `${report.dimensions.finished_dimensions_supported ? "Nominal dimensions at the stated gauge" : "Source layout only; finished dimensions are unresolved"}: ${report.dimensions.dimension_note}`;
  document.getElementById("inspectYarnSummary").textContent =
    `Total declared yarn: ${number(bom.total_yarn_m)} m · with ${number(bom.waste_factor_pct, 1)}% allowance: ${number(bom.total_with_waste_m)} m · estimated mass: ${number(bom.total_weight_g)} g · skeins: ${number(bom.total_skeins, 0)}. Unknown quantities remain unknown. Include finishing tails and extra swatches in your allowance; they are not added automatically.`;
  document.getElementById("inspectPre").textContent = res.text;
  const dl = document.getElementById("inspectDownloads");
  makeDownload(dl, "knit_inspection.json", JSON.stringify(report, null, 2) + "\n", "application/json");
  makeDownload(dl, "knit_inspection.txt", res.text);
  document.getElementById("inspectOut").hidden = false;
}

function failEngine(message) {
  engineReady = false;
  latestRequestByKind.nedoWeights = ++reqId;
  clearNedoWeightsState("No NeDO weights loaded", { resetInput: true });
  pendingOutlineRequests.clear();
  pendingPulloverRequests.clear();
  pendingExportRequests.clear();
  pendingSurfaceRequests.clear();
  pendingDrapeRequests.clear();
  pendingDyeRequests.clear();
  pendingDyeExportRequests.clear();
  pendingShellRequests.clear();
  pendingInspectRequests.clear();
  invalidateSwatch();
  invalidatePanel();
  invalidateOutline();
  invalidatePullover();
  invalidateExport();
  invalidateSurface();
  invalidateDrape();
  invalidateDye();
  invalidateDyeExport();
  invalidateShell();
  invalidateInspect();
  statusEl.textContent = "Engine unavailable.";
  runSwatchBtn.disabled = true;
  runPanelBtn.disabled = true;
  runOutlineBtn.disabled = true;
  cancelOutlineBtn.disabled = true;
  runPulloverBtn.disabled = true;
  runExportBtn.disabled = true;
  runSurfaceBtn.disabled = true;
  runDrapeBtn.disabled = true;
  runDyeBtn.disabled = true;
  runDyeExportBtn.disabled = true;
  cancelDyeExportBtn.disabled = true;
  runShellBtn.disabled = true;
  cancelShellBtn.disabled = true;
  runInspectBtn.disabled = true;
  cancelInspectBtn.disabled = true;
  showError(message);
}

function isStaleReply(msg) {
  return Boolean(
    msg.request &&
    msg.kind &&
    latestRequestByKind[msg.kind] &&
    msg.request !== latestRequestByKind[msg.kind]
  );
}

function clearNedoWeightsState(message = "No NeDO weights loaded", { resetInput = false } = {}) {
  nedoWeightsRequest = 0;
  nedoWeightsSummary = null;
  const status = document.getElementById("drapeNedoWeightsStatus");
  if (status) status.textContent = message;
  if (resetInput) {
    const input = document.getElementById("drapeNedoWeightsFile");
    if (input) input.value = "";
  }
}

function startWorker() {
  // File reads outlive workers; a retired source must not enter the replacement engine.
  latestRequestByKind.nedoWeights = ++reqId;
  clearNedoWeightsState("No NeDO weights loaded", { resetInput: true });
  const activeWorker = new Worker("knit-worker.js", { type: "module" });
  worker = activeWorker;
  activeWorker.onerror = (event) => {
    if (worker !== activeWorker) return;
    failEngine(String(event?.message || "Knitting & dyeing worker failed to load."));
  };
  activeWorker.onmessageerror = () => {
    if (worker !== activeWorker) return;
    failEngine("Knitting & dyeing worker returned an unreadable message.");
  };
  activeWorker.onmessage = ({ data: msg }) => {
    if (worker !== activeWorker) return;
    if (msg.kind === "outline" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingOutlineRequests.delete(msg.request);
      cancelOutlineBtn.disabled = pendingOutlineRequests.size === 0;
    }
    if (msg.kind === "pullover" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingPulloverRequests.delete(msg.request);
      cancelPulloverBtn.disabled = pendingPulloverRequests.size === 0;
    }
    if (msg.kind === "export" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingExportRequests.delete(msg.request);
      cancelExportBtn.disabled = pendingExportRequests.size === 0;
    }
    if (msg.kind === "surface" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingSurfaceRequests.delete(msg.request);
      syncCancelDrapeBtn();
    }
    if (msg.kind === "drape" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingDrapeRequests.delete(msg.request);
      syncCancelDrapeBtn();
    }
    if (msg.kind === "dye" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingDyeRequests.delete(msg.request);
      cancelDyeBtn.disabled = pendingDyeRequests.size === 0;
    }
    if (msg.kind === "dye_export" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingDyeExportRequests.delete(msg.request);
      cancelDyeExportBtn.disabled = pendingDyeExportRequests.size === 0;
    }
    if (msg.kind === "shell" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingShellRequests.delete(msg.request);
      cancelShellBtn.disabled = pendingShellRequests.size === 0;
    }
    if (msg.kind === "inspect" && ["refusal", "error", "result"].includes(msg.type)) {
      pendingInspectRequests.delete(msg.request);
      cancelInspectBtn.disabled = pendingInspectRequests.size === 0;
    }
    if (msg.type === "ready") {
      engineReady = true;
      statusEl.textContent = "Local WASM knitting & dyeing engine ready.";
      runSwatchBtn.disabled = false;
      runPanelBtn.disabled = false;
      runOutlineBtn.disabled = false;
      runPulloverBtn.disabled = false;
      runExportBtn.disabled = false;
      runSurfaceBtn.disabled = false;
      runDrapeBtn.disabled = false;
      runDyeBtn.disabled = false;
      runDyeExportBtn.disabled = false;
      runShellBtn.disabled = false;
      runInspectBtn.disabled = false;
    } else if (msg.type === "loadError") {
      failEngine(msg.message);
    } else if (msg.type === "refusal") {
      targetByRequest.delete(msg.request);
      swatchContextByRequest.delete(msg.request);
      panelContextByRequest.delete(msg.request);
      outlineContextByRequest.delete(msg.request);
      exportPatternByRequest.delete(msg.request);
      drapePatternByRequest.delete(msg.request);
      if (isStaleReply(msg)) return;
      if (msg.kind === "swatch") clearSwatchResult();
      if (msg.kind === "panel") clearPanelResult();
      if (msg.kind === "outline") clearOutlineResult();
      if (msg.kind === "export") clearExportResult();
      if (msg.kind === "pullover") clearPulloverResult();
      if (msg.kind === "surface") clearSurfaceResult();
      if (msg.kind === "drape") clearDrapeResult();
      if (msg.kind === "dye") clearDyeResult();
      if (msg.kind === "dye_export") clearDyeExportResult();
      if (msg.kind === "shell") clearShellResult();
      if (msg.kind === "inspect") clearInspectResult();
      if (msg.kind === "nedoWeights") clearNedoWeightsState("NeDO weights rejected");
      statusEl.textContent = `Refused (${msg.code}).`;
      showError(`[${msg.code}] ${msg.message}`);
    } else if (msg.type === "error") {
      targetByRequest.delete(msg.request);
      swatchContextByRequest.delete(msg.request);
      panelContextByRequest.delete(msg.request);
      outlineContextByRequest.delete(msg.request);
      exportPatternByRequest.delete(msg.request);
      drapePatternByRequest.delete(msg.request);
      if (isStaleReply(msg)) return;
      if (msg.kind === "swatch") clearSwatchResult();
      if (msg.kind === "panel") clearPanelResult();
      if (msg.kind === "outline") clearOutlineResult();
      if (msg.kind === "export") clearExportResult();
      if (msg.kind === "pullover") clearPulloverResult();
      if (msg.kind === "surface") clearSurfaceResult();
      if (msg.kind === "drape") clearDrapeResult();
      if (msg.kind === "dye") clearDyeResult();
      if (msg.kind === "dye_export") clearDyeExportResult();
      if (msg.kind === "shell") clearShellResult();
      if (msg.kind === "inspect") clearInspectResult();
      if (msg.kind === "nedoWeights") clearNedoWeightsState("NeDO weights rejected");
      statusEl.textContent = "Error.";
      showError(msg.message);
    } else if (msg.type === "nedoWeights") {
      if (isStaleReply(msg)) return;
      clearError();
      nedoWeightsRequest = msg.request;
      nedoWeightsSummary = msg.summary || null;
      const hdr = msg.summary?.header || {};
      const sha = typeof msg.summary?.payload_sha256 === "string"
        ? msg.summary.payload_sha256.slice(0, 12)
        : "verified";
      const status = document.getElementById("drapeNedoWeightsStatus");
      if (status) {
        status.textContent = `Loaded local weights (W=${hdr.width ?? "?"}, D=${hdr.depth ?? "?"}, ${msg.summary?.param_count ?? "?"} params, sha256=${sha}…)`;
      }
      statusEl.textContent = "Validated local NeDO weights.";
    } else if (msg.type === "nedoWeightsCleared") {
      if (isStaleReply(msg)) return;
      clearNedoWeightsState();
    } else if (msg.type === "result") {
      const target = targetByRequest.get(msg.request);
      targetByRequest.delete(msg.request);
      const swatchContext = swatchContextByRequest.get(msg.request);
      swatchContextByRequest.delete(msg.request);
      const panelContext = panelContextByRequest.get(msg.request);
      panelContextByRequest.delete(msg.request);
      const outlineContext = outlineContextByRequest.get(msg.request);
      outlineContextByRequest.delete(msg.request);
      const exportContext = exportPatternByRequest.get(msg.request);
      exportPatternByRequest.delete(msg.request);
      const drapeContext = drapePatternByRequest.get(msg.request);
      drapePatternByRequest.delete(msg.request);
      if (isStaleReply(msg)) return;
      clearError();
      statusEl.textContent = `Completed ${msg.kind}.`;
      try {
        if (msg.kind === "swatch") renderSwatch(msg.result, swatchContext);
        else if (msg.kind === "panel") renderPanel(msg.result, panelContext);
        else if (msg.kind === "outline") renderOutline(msg.result, outlineContext);
        else if (msg.kind === "pullover") renderPullover(msg.result);
        else if (msg.kind === "export") renderExport(msg.result, exportContext);
        else if (msg.kind === "surface") renderSurface(msg.result, msg.result_json);
        else if (msg.kind === "drape") renderDrape(msg.result, drapeContext);
        else if (msg.kind === "dye" && target) renderDye(msg.result, target.pixels, target.w, target.h, target);
        else if (msg.kind === "dye_export") renderDyeExport(msg.result);
        else if (msg.kind === "shell") renderShell(msg.result);
        else if (msg.kind === "inspect") renderInspect(msg.result);
      } catch (err) {
        if (msg.kind === "swatch") clearSwatchResult();
        if (msg.kind === "panel") clearPanelResult();
        if (msg.kind === "outline") clearOutlineResult();
        if (msg.kind === "export") clearExportResult();
        if (msg.kind === "pullover") clearPulloverResult();
        if (msg.kind === "surface") clearSurfaceResult();
        if (msg.kind === "drape") clearDrapeResult();
        if (msg.kind === "dye") clearDyeResult();
        if (msg.kind === "dye_export") clearDyeExportResult();
        if (msg.kind === "shell") clearShellResult();
        if (msg.kind === "inspect") clearInspectResult();
        statusEl.textContent = "Render refused.";
        showError(String(err?.message || err));
      }
    }
  };
}

runSwatchBtn.addEventListener("click", () => {
  clearError();
  if (latestSwatchTemplate?.origin !== "imported") document.getElementById("swatchTemplateFile").value = "";
  invalidateSwatch();
  if (!engineReady) {
    statusEl.textContent = "Engine unavailable.";
    showError("Wait for the local engine to finish loading.");
    return;
  }
  let needles;
  let coursesPerZone;
  let cams;
  try {
    needles = parseIntRange("swatchNeedles", "Needles", 4, 80);
    coursesPerZone = parseIntRange("swatchCourses", "Courses / Cam Zone", 1, 200);
    const rawCams = document.getElementById("swatchCams").value.split(",");
    cams = rawCams.map((token) => {
      const trimmed = token.trim();
      if (!trimmed) throw new Error("Cam settings must be a comma-separated list of finite numbers.");
      const num = Number(trimmed);
      if (!Number.isFinite(num)) throw new Error(`Invalid cam setting: "${trimmed}".`);
      return num;
    });
  } catch (err) {
    statusEl.textContent = "Invalid input.";
    showError(String(err?.message || err));
    return;
  }
  const machine = document.getElementById("swatchMachine").value;
  const materialSha256 = document.getElementById("swatchMaterialSha256").value.trim();
  const request = latestRequestByKind.swatch;
  swatchContextByRequest.set(request, { machine, material_sha256: materialSha256, cam_settings: [...cams] });
  statusEl.textContent = "Generating verified calibration swatch kit…";
  worker.postMessage({
    type: "swatch",
    request,
    payload: {
      machine,
      yarn_id: document.getElementById("swatchYarn").value.trim() || "merino-200tex",
      ...(materialSha256 ? { material_sha256: materialSha256 } : {}),
      needles,
      courses_per_zone: coursesPerZone,
      cam_settings: cams,
    },
  });
});

document.getElementById("swatchTemplateFile").addEventListener("change", async () => {
  clearError();
  const file = document.getElementById("swatchTemplateFile").files[0];
  const revision = ++swatchTemplateRevision;
  latestRequestByKind.swatch = ++reqId;
  swatchContextByRequest.clear();
  if (!file) return;
  try {
    if (!Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("A saved swatch template must be a nonempty JSON file no larger than 4 MiB.");
    }
    statusEl.textContent = "Reading saved swatch template; the current observation remains available…";
    const text = await readSourceText(file);
    if (revision !== swatchTemplateRevision) return;
    if (new TextEncoder().encode(text).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The saved swatch template exceeds the 4 MiB budget.");
    }
    const source = swatchTemplateSource(JSON.parse(text), `Saved template ${file.name || "JSON"}`);
    // Commit a replacement only after source admission; a malformed file preserves current work.
    invalidateSwatch();
    resetSwatchRecordSource();
    adoptSwatchTemplate(source);
    statusEl.textContent = "Swatch template loaded. Enter your actual washed and blocked observations.";
  } catch (error) {
    if (revision !== swatchTemplateRevision) return;
    showError(`Swatch template import refused: ${String(error?.message || error)}`);
    statusEl.textContent = "Template import refused. The current observation was preserved.";
  }
});

useGeneratedSwatchTemplateBtn.addEventListener("click", () => {
  clearError();
  if (!latestGeneratedSwatchTemplate) {
    showError("Generate a kit with exact source identities before using it for measurements.");
    return;
  }
  resetSwatchRecordSource();
  document.getElementById("swatchTemplateFile").value = "";
  adoptSwatchTemplate(latestGeneratedSwatchTemplate);
  statusEl.textContent = "Selected the current generated kit. Enter its actual washed and blocked observations.";
});

createSwatchRecordBtn.addEventListener("click", () => {
  clearError();
  invalidateSwatchRecord();
  try {
    const record = authoredSwatchRecord();
    const text = JSON.stringify(record, null, 2) + "\n";
    if (new TextEncoder().encode(text).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The authored swatch record exceeds the 4 MiB budget.");
    }
    latestSwatchRecord = Object.freeze({ id: record.id, qualification_json: text, machine: latestSwatchTemplate.machine });
    makeDownload(document.getElementById("swatchRecordDownloads"), "swatch_qualification.json", text, "application/json");
    document.getElementById("swatchRecordPre").textContent = text;
    document.getElementById("swatchRecordStatus").textContent =
      `Authored observation ${record.id}. Native garment checks have not yet run; this record is not a sealed certificate or independent physical validation.`;
    useSwatchRecordForExportBtn.disabled = false;
    statusEl.textContent = "Measured swatch record prepared from your observations.";
  } catch (error) {
    showError(String(error?.message || error));
    statusEl.textContent = "Swatch measurement record refused.";
  }
});

useSwatchRecordForExportBtn.addEventListener("click", () => {
  clearError();
  swatchTemplateRevision += 1;
  if (!latestSwatchRecord) {
    showError("Create a complete swatch measurement record before sending it to Section 4.");
    return;
  }
  handedOffSwatchQualification = latestSwatchRecord;
  document.getElementById("exportQualification").value = "";
  if (latestSwatchRecord.machine && Object.hasOwn(PANEL_MACHINE_DEFAULTS, latestSwatchRecord.machine)) {
    document.getElementById("exportMachine").value = latestSwatchRecord.machine;
    applyShapeMachineDefaults();
  }
  invalidateExport();
  selectExportMode();
  statusEl.textContent = "Authored swatch record loaded in Section 4. Select the matching material digest and garment inputs, then run native verification.";
});

clearExportQualificationHandoffBtn.addEventListener("click", () => {
  swatchTemplateRevision += 1;
  clearExportQualificationHandoff();
  invalidateExport();
  selectExportMode();
  clearError();
  statusEl.textContent = "Cleared the authored swatch record from Section 4.";
});

for (const id of SWATCH_RECORD_INPUT_IDS) {
  document.getElementById(id).addEventListener("input", invalidateSwatchRecord);
  document.getElementById(id).addEventListener("change", invalidateSwatchRecord);
}

useSwatchForDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestSwatchKnit) {
    showError("Generate a calibration swatch kit in Section 1 first before sending it to Section 6 yarn dyeing.");
    return;
  }
  handedOffDyePattern = { ...latestSwatchKnit };
  document.getElementById("dyePatternFile").value = "";
  document.getElementById("dyeDrapeReceiptFile").value = "";
  document.getElementById("dyeKnitoutFile").value = "";
  document.getElementById("dyeKnitMachine").value = "";
  document.getElementById("dyeYarnRun").value = "";
  document.getElementById("dyeMode").value = "auto";
  document.getElementById("dyeAgeClass").value = "calibration_swatch_only";
  invalidateDye();
  selectDyeMode();
  updateDyePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDyePattern.pattern_name}${handedOffDyePattern.knitout_text ? " and its Knitout v2 program" : ""} from Section 1 into Section 6 Yarn Dyeing (mode: auto). Optimize directly, or switch to Regime 3 with a dancer-arm rig JSON to synthesize its inline intake timeline.`;
});

for (const id of ["swatchMachine", "swatchYarn", "swatchMaterialSha256", "swatchNeedles", "swatchCourses", "swatchCams"]) {
  const control = document.getElementById(id);
  const changed = () => {
    if (latestSwatchTemplate?.origin !== "imported") document.getElementById("swatchTemplateFile").value = "";
    invalidateSwatch();
  };
  control.addEventListener("input", changed);
  control.addEventListener("change", changed);
}

runPanelBtn.addEventListener("click", async () => {
  clearError();
  invalidatePanel();
  if (!engineReady) {
    statusEl.textContent = "Engine unavailable.";
    showError("Wait for the local engine to finish loading.");
    return;
  }
  const request = latestRequestByKind.panel;
  const connectedIncreases = document.getElementById("panelIncreases").value === "connected";
  let hem;
  let chest;
  let length;
  let rib;
  let panelRibKind;
  let neckWidth;
  let neckDepth;
  let shoulderPairs;
  try {
    hem = parseFiniteInput("panelHem", "Hem Width (mm)");
    chest = parseFiniteInput("panelChest", "Chest Width (mm)");
    length = parseFiniteInput("panelLength", "Length (mm)");
    if (hem <= 0 || chest <= 0 || length <= 0) {
      throw new Error("Panel widths and length must be positive numbers.");
    }
    rib = parseIntRange("panelRib", "Rib Hem Courses", 0, 200);
    panelRibKind = document.getElementById("panelRibKind").value || "rib_1x1";
    if (!["rib_1x1", "rib_2x2", "garter", "seed"].includes(panelRibKind)) {
      throw new Error("Border Rib Kind must be rib_1x1, rib_2x2, garter, or seed.");
    }
    if (rib === 0 && panelRibKind !== "rib_1x1") {
      throw new Error("Border Rib Kind requires Rib Hem Courses > 0 (or reset Border Rib Kind to 1x1 Rib).");
    }
    neckWidth = parseFiniteInput("panelNeckWidth", "Neck Opening Width (mm)");
    neckDepth = parseFiniteInput("panelNeckDepth", "Neck Drop (mm)");
    shoulderPairs = parseIntRange("panelShoulderPairs", "Short-Row Pairs per Shoulder", 0, 30);
    if (neckWidth < 0 || neckWidth >= chest || neckDepth < 0 || neckDepth >= length) {
      throw new Error("Neck opening width and drop must be nonnegative and smaller than the panel chest width and length.");
    }
    if ((neckWidth > 0) !== (neckDepth > 0)) {
      throw new Error("Set both neckline dimensions to zero for a straight top, or supply both a positive width and drop.");
    }
    if (shoulderPairs > 0 && neckWidth === 0) {
      throw new Error("Shoulder short rows require a positive neck opening width and drop.");
    }
  } catch (err) {
    statusEl.textContent = "Invalid input.";
    showError(String(err?.message || err));
    return;
  }
  const machine = document.getElementById("panelMachine").value;
  const defaults = PANEL_MACHINE_DEFAULTS[machine] || PANEL_MACHINE_DEFAULTS["kniterate-7e"];
  const isBrotherAyab = machine === "brother-kh930-ayab" || machine === "brother-kh270-ayab";
  if (rib > 0 && isBrotherAyab) {
    statusEl.textContent = "Unsupported construction.";
    showError("This single-bed Brother profile cannot form the requested rib. Set Rib Hem Courses to zero or choose a double-bed profile.");
    return;
  }
  const armholeDepth = isBrotherAyab ? 0 : Math.min(95, Math.max(10, Math.round(length * 0.31)));
  const armholeInset = isBrotherAyab ? 0 : Math.min(36, Math.max(0, Math.round(chest * 0.13)));
  let source;
  try {
    const file = document.getElementById("panelQualification").files[0];
    const digest = document.getElementById("panelMaterialSha256").value.trim();
    if (file || digest) {
      if (!file || !/^[0-9a-fA-F]{64}$/.test(digest)) {
        throw new Error("Select the swatch file and supply its independent 64-character source material SHA-256.");
      }
      if (!Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_EXPORT_INPUT_BYTES) {
        throw new Error("Swatch qualification must be a nonempty JSON file within 4 MiB.");
      }
      const qualificationJson = await readSourceText(file);
      if (request !== latestRequestByKind.panel || !engineReady) return;
      source = { swatch: { qualification_json: qualificationJson, material_sha256: digest } };
    } else {
      source = { gauge: readDraftGauge("panel", defaults.needle_pitch_mm) };
    }
    const defaultPanelSecondary =
      neckDepth > 0 && defaults.secondary_carrier_id === "2"
        ? "3"
        : defaults.secondary_carrier_id;
    const texture = buildTextureSpec(panelTextureEls(), defaults, {
      defaultSecondaryCarrier: defaultPanelSecondary,
    });
    const textureZone = parseOptionalTextureZone("panelZoneStart", "panelZoneEnd", texture);
    const payload = {
      machine,
      ...source,
      shoulder_short_row_pairs: shoulderPairs,
      ...(connectedIncreases ? { connected_increases: true } : {}),
      ...(panelRibKind !== "rib_1x1" ? { rib_kind: panelRibKind } : {}),
      ...(texture ? { texture } : {}),
      ...(textureZone ? { texture_zone: textureZone } : {}),
      panel: {
        name: "workbench_panel",
        wearer_age_class: document.getElementById("panelAgeClass").value,
        hem_width_mm: hem,
        chest_width_mm: chest,
        length_mm: length,
        armhole_depth_mm: armholeDepth,
        armhole_inset_total_mm: armholeInset,
        neck_width_mm: neckWidth,
        neck_depth_mm: neckDepth,
        rib_hem_courses: rib,
        cam_setting: defaults.cam_setting,
        yarn_id: "workbench-yarn",
        carrier_id: defaults.carrier_id,
        has_hood_or_neck_drawstring: false,
      },
    };
    if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The encoded panel request exceeds the 4 MiB budget.");
    }
    panelContextByRequest.set(request, { machine });
    statusEl.textContent = "Drafting shaped panel…";
    worker.postMessage({ type: "panel", request, payload });
  } catch (err) {
    if (request !== latestRequestByKind.panel) return;
    statusEl.textContent = "Panel draft refused.";
    showError(String(err?.message || err));
  }
});

usePanelForExportBtn.addEventListener("click", () => {
  clearError();
  if (!latestPanelKnit) {
    showError("Draft a shaped panel in Section 2 first before sending it to Section 4 export.");
    return;
  }
  handedOffExportPattern = { ...latestPanelKnit };
  document.getElementById("exportPattern").value = "";
  document.getElementById("exportKind").value = "saved";
  if (handedOffExportPattern.machine && Object.hasOwn(PANEL_MACHINE_DEFAULTS, handedOffExportPattern.machine)) {
    document.getElementById("exportMachine").value = handedOffExportPattern.machine;
  }
  invalidateExport();
  selectExportMode();
  updateExportPatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffExportPattern.pattern_name} from Section 2 into Section 4 Export (saved pattern). Add swatch qualification or drape receipt if required, then verify and build ZIP.`;
});

usePanelForDrapeBtn.addEventListener("click", () => {
  clearError();
  if (!latestPanelKnit) {
    showError("Draft a shaped panel in Section 2 first before sending it to Section 5 drape.");
    return;
  }
  handedOffDrapePattern = { ...latestPanelKnit };
  document.getElementById("drapePattern").value = "";
  invalidateSurface();
  invalidateDrape();
  updateDrapePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDrapePattern.pattern_name} from Section 2 into Section 5. Preview the 3D stitch surface now, or supply material, measurements, and body model to simulate drape.`;
});

usePanelForDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestPanelKnit) {
    showError("Draft a shaped panel in Section 2 first before sending it to Section 6 yarn dyeing.");
    return;
  }
  handedOffDyePattern = {
    ...latestPanelKnit,
    receipt_json: null,
    knitout_text: null,
    knit_machine: null,
    source_section: "Section 2",
  };
  document.getElementById("dyePatternFile").value = "";
  document.getElementById("dyeDrapeReceiptFile").value = "";
  document.getElementById("dyeKnitoutFile").value = "";
  document.getElementById("dyeKnitMachine").value = "";
  document.getElementById("dyeYarnRun").value = "";
  document.getElementById("dyeMode").value = "auto";
  if (document.getElementById("dyeRegime").value === "regime3_inline_dancer") {
    document.getElementById("dyeRegime").value = "auto";
  }
  if (handedOffDyePattern.wearer_age_class) {
    document.getElementById("dyeAgeClass").value = handedOffDyePattern.wearer_age_class;
  }
  invalidateDye();
  selectDyeMode();
  updateDyePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDyePattern.pattern_name} from Section 2 into Section 6 Yarn Dyeing (mode: auto). Optimize to plan its stitch-mapped yarn dye schedule.`;
});

usePanelForInspectBtn.addEventListener("click", () => {
  handoffPatternToInspect(latestPanelKnit, "Section 2");
});

function panelTextureEls() {
  return {
    texture: document.getElementById("panelTexture"),
    colorworkOptions: document.getElementById("panelColorworkOptions"),
    stripeOptions: document.getElementById("panelStripeOptions"),
    fairIsleOptions: document.getElementById("panelFairIsleOptions"),
    secondaryCarrier: document.getElementById("panelSecondaryCarrier"),
    secondaryYarn: document.getElementById("panelSecondaryYarn"),
    stripePrimary: document.getElementById("panelStripePrimary"),
    stripeSecondary: document.getElementById("panelStripeSecondary"),
    fairIsleMotif: document.getElementById("panelFairIsleMotif"),
    fairIsleTrapFloats: document.getElementById("panelFairIsleTrapFloats"),
  };
}

function pulloverTextureEls() {
  return {
    texture: document.getElementById("pulloverTexture"),
    colorworkOptions: document.getElementById("pulloverColorworkOptions"),
    stripeOptions: document.getElementById("pulloverStripeOptions"),
    fairIsleOptions: document.getElementById("pulloverFairIsleOptions"),
    secondaryCarrier: document.getElementById("pulloverSecondaryCarrier"),
    secondaryYarn: document.getElementById("pulloverSecondaryYarn"),
    stripePrimary: document.getElementById("pulloverStripePrimary"),
    stripeSecondary: document.getElementById("pulloverStripeSecondary"),
    fairIsleMotif: document.getElementById("pulloverFairIsleMotif"),
    fairIsleTrapFloats: document.getElementById("pulloverFairIsleTrapFloats"),
  };
}

function outlineTextureEls() {
  return {
    texture: document.getElementById("outlineTexture"),
    colorworkOptions: document.getElementById("outlineColorworkOptions"),
    stripeOptions: document.getElementById("outlineStripeOptions"),
    fairIsleOptions: document.getElementById("outlineFairIsleOptions"),
    secondaryCarrier: document.getElementById("outlineSecondaryCarrier"),
    secondaryYarn: document.getElementById("outlineSecondaryYarn"),
    stripePrimary: document.getElementById("outlineStripePrimary"),
    stripeSecondary: document.getElementById("outlineStripeSecondary"),
    fairIsleMotif: document.getElementById("outlineFairIsleMotif"),
    fairIsleTrapFloats: document.getElementById("outlineFairIsleTrapFloats"),
  };
}

function buildTextureSpec(els, defaults, { defaultSecondaryCarrier = defaults.secondary_carrier_id } = {}) {
  const textureKind = els.texture.value || "stockinette";
  if (textureKind === "stockinette") return null;
  if (textureKind === "basketweave") {
    return { kind: "basketweave", block_wales: 3, block_courses: 3 };
  }
  if (textureKind === "horizontal_stripes" || textureKind === "stranded_fair_isle") {
    const secondaryCarrier = els.secondaryCarrier.value.trim()
      || defaultSecondaryCarrier;
    const secondaryYarn = els.secondaryYarn.value.trim();
    if (!secondaryCarrier || !/^[!-~]+$/.test(secondaryCarrier) || /[;,]/.test(secondaryCarrier)) {
      throw new Error("Secondary carrier must be one ASCII token without whitespace, commas or semicolons.");
    }
    if (secondaryCarrier === defaults.carrier_id) {
      throw new Error(`Secondary carrier must differ from primary carrier '${defaults.carrier_id}'.`);
    }
    if (!secondaryYarn) {
      throw new Error("Supply a non-empty secondary yarn ID for 2-color stitch patterns.");
    }
    if (textureKind === "horizontal_stripes") {
      const primaryCourses = Number(els.stripePrimary.value);
      const secondaryCourses = Number(els.stripeSecondary.value);
      if (!Number.isInteger(primaryCourses) || primaryCourses < 1 ||
          !Number.isInteger(secondaryCourses) || secondaryCourses < 1) {
        throw new Error("Stripe course counts must be whole numbers of at least 1.");
      }
      return {
        kind: "horizontal_stripes",
        secondary_carrier: secondaryCarrier,
        secondary_yarn_id: secondaryYarn,
        primary_courses: primaryCourses,
        secondary_courses: secondaryCourses,
      };
    }
    const motifRows = els.fairIsleMotif.value
      .split("\n")
      .map((line) => line.replace(/\r$/, ""))
      .filter((line) => line.length > 0);
    if (!motifRows.length) {
      throw new Error("Supply at least one Fair Isle motif row (use '.' or '0' for Feeder A, '#' or '1' for Feeder B).");
    }
    const expectedWidth = motifRows[0].length;
    if (motifRows.some((row) => row.length !== expectedWidth || !/^[.0 #1]+$/.test(row))) {
      throw new Error("Fair Isle motif rows must share one rectangular width and use only '.', '0', ' ', '#', or '1'.");
    }
    return {
      kind: "stranded_fair_isle",
      secondary_carrier: secondaryCarrier,
      secondary_yarn_id: secondaryYarn,
      motif_rows: motifRows,
      tile_wales: true,
      tile_courses: true,
      trap_long_floats: els.fairIsleTrapFloats.checked,
    };
  }
  return { kind: textureKind };
}

function parseOptionalTextureZone(startId, endId, texture) {
  const zoneStartRaw = document.getElementById(startId).value.trim();
  const zoneEndRaw = document.getElementById(endId).value.trim();
  if (!zoneStartRaw && !zoneEndRaw) return undefined;
  if (!texture) {
    throw new Error("Texture Start/End Course bounds require choosing a non-stockinette stitch texture.");
  }
  const startCourse = zoneStartRaw ? parseIntRange(startId, "Texture Start Course", 1, 5000) : undefined;
  const endCourse = zoneEndRaw ? parseIntRange(endId, "Texture End Course", 1, 5000) : undefined;
  if (startCourse !== undefined && endCourse !== undefined && startCourse > endCourse) {
    throw new Error("Texture Start Course cannot exceed Texture End Course.");
  }
  return {
    ...(startCourse !== undefined ? { start_course: startCourse } : {}),
    ...(endCourse !== undefined ? { end_course: endCourse } : {}),
  };
}

function updateTextureUi(els) {
  const kind = els.texture.value || "stockinette";
  const isStripes = kind === "horizontal_stripes";
  const isFairIsle = kind === "stranded_fair_isle";
  els.colorworkOptions.hidden = !(isStripes || isFairIsle);
  els.stripeOptions.hidden = !isStripes;
  els.fairIsleOptions.hidden = !isFairIsle;
}
updateTextureUi(panelTextureEls());
updateTextureUi(outlineTextureEls());
updateTextureUi(pulloverTextureEls());

for (const id of ["panelMachine", "panelAgeClass", "panelHem", "panelChest", "panelLength",
  "panelRib", "panelRibKind", "panelNeckWidth", "panelNeckDepth", "panelShoulderPairs", "panelIncreases",
  "panelTexture", "panelZoneStart", "panelZoneEnd", "panelSecondaryCarrier", "panelSecondaryYarn", "panelStripePrimary",
  "panelStripeSecondary", "panelFairIsleMotif", "panelFairIsleTrapFloats",
  "panelGaugeWales", "panelGaugeCourses", "panelGaugeYarnTex", "panelGaugeThickness", "panelGaugeRelaxed",
  "panelQualification", "panelMaterialSha256"]) {
  const control = document.getElementById(id);
  const changed = () => {
    if (id.startsWith("panelGauge")) editedDraftGauges.add("panel");
    if (id === "panelMachine") applyDraftGaugePrior("panel");
    if (id === "panelTexture") updateTextureUi(panelTextureEls());
    if (id === "panelQualification") syncDraftGaugeControls("panel");
    invalidatePanel();
  };
  control.addEventListener("input", changed);
  control.addEventListener("change", changed);
}

function applyOutlinePreset(presetKey) {
  const key = presetKey || document.getElementById("outlinePreset").value || "scoop_neck_front";
  const text = outlinePresetText(key);
  if (text === null) return;
  document.getElementById("outlinePoints").value = text;
  document.getElementById("outlineName").value = key;
}

const SVG_NON_PATH_SHAPE_TAGS = new Set(["rect", "circle", "ellipse", "polygon", "polyline", "line", "use"]);

function extractSvgPathFromMarkup(markup) {
  if (typeof DOMParser !== "function") {
    throw new Error("This browser cannot parse SVG markup locally; paste the closed path d=\"M … Z\" string directly.");
  }
  const parsed = new DOMParser().parseFromString(String(markup || ""), "image/svg+xml");
  const root = parsed.documentElement;
  if (!root || String(root.localName || root.nodeName || "").toLowerCase() !== "svg") {
    throw new Error("SVG outline file could not be parsed as an <svg> document.");
  }
  const nodes = [root, ...Array.from(parsed.querySelectorAll("*"))];
  const paths = [];
  for (const el of nodes) {
    const tag = String(el.localName || el.nodeName || "").toLowerCase();
    if (tag === "parsererror") {
      throw new Error("SVG outline file contains malformed XML.");
    }
    if (BLOCKED_SVG_TAGS.has(tag)) {
      throw new Error(`Refused unsafe <${tag}> element in SVG outline document.`);
    }
    if (SVG_NON_PATH_SHAPE_TAGS.has(tag)) {
      throw new Error(`SVG outline contains a <${tag}> primitive; convert all shapes to a single closed <path d="M … Z"> before importing.`);
    }
    if (tag === "style" && /(?:^|[^-\w])(?:transform|translate|scale|rotate)\s*:/i.test(String(el.textContent || ""))) {
      throw new Error("SVG transform attributes are not applied automatically; flatten transforms to path coordinates before importing.");
    }
    for (const attr of Array.from(el.attributes || [])) {
      const attrName = String(attr.name || "").toLowerCase();
      const attrValue = String(attr.value || "").trim();
      if ((attrName === "transform" && attrValue) ||
          (attrName === "style" && /(?:^|[^-\w])(?:transform|translate|scale|rotate)\s*:/i.test(attrValue))) {
        throw new Error("SVG transform attributes are not applied automatically; flatten transforms to path coordinates before importing.");
      }
    }
    if (tag === "path") paths.push(el);
  }
  if (paths.length === 0) {
    throw new Error('SVG document contains no <path> element; supply a single closed <path d="M … Z">.');
  }
  if (paths.length > 1) {
    throw new Error(`SVG document contains ${paths.length} <path> elements; supply a single closed outline path.`);
  }
  const dAttr = Array.from(paths[0].attributes || []).find((a) => String(a.name || "").toLowerCase() === "d");
  const d = String(dAttr?.value || "").trim();
  if (!d) {
    throw new Error("SVG <path> element has an empty d attribute.");
  }
  return d;
}

function parseOutlinePointsArray(rawPoints) {
  if (!Array.isArray(rawPoints) || rawPoints.length < 3) {
    throw new Error("Supply a JSON array of at least 3 [x_mm, y_mm] polygon vertices (or an object with outline_mm / panel.outline_mm).");
  }
  if (rawPoints.length > 2000) {
    throw new Error("Outline polygon exceeds the 2,000-vertex engine limit.");
  }
  return rawPoints.map((pt, i) => {
    if (!Array.isArray(pt) || pt.length !== 2 || !Number.isFinite(pt[0]) || !Number.isFinite(pt[1])) {
      throw new Error(`Outline vertex ${i} must be a pair [x_mm, y_mm] of finite numbers.`);
    }
    return [pt[0], pt[1]];
  });
}

function parseOutlineGeometryInput(rawText) {
  const trimmed = String(rawText || "").trim();
  if (!trimmed) {
    throw new Error("Select a starting shape preset, enter [[x_mm, y_mm], …] vertices or an SVG path (M … Z), or load an outline file.");
  }
  if (trimmed.startsWith("<")) {
    return { kind: "svg_path", svg_path: extractSvgPathFromMarkup(trimmed) };
  }
  if (trimmed.startsWith("[") || trimmed.startsWith("{")) {
    let parsed;
    try {
      parsed = JSON.parse(trimmed);
    } catch (err) {
      throw new Error(`Outline JSON could not be parsed: ${err?.message || err}`);
    }
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const hasSvgPath = Object.hasOwn(parsed, "svg_path") && parsed.svg_path !== null;
      const hasOutline = Object.hasOwn(parsed, "outline_mm") ||
        (parsed.panel && typeof parsed.panel === "object" && Object.hasOwn(parsed.panel, "outline_mm"));
      if (hasSvgPath && hasOutline) {
        throw new Error("Supply geometry once: either outline_mm or svg_path, not both.");
      }
      if (hasSvgPath) {
        if (typeof parsed.svg_path !== "string" || !parsed.svg_path.trim()) {
          throw new Error("svg_path must be a nonempty SVG path string.");
        }
        return { kind: "svg_path", svg_path: parsed.svg_path.trim() };
      }
      const rawPoints = Array.isArray(parsed.outline_mm)
        ? parsed.outline_mm
        : (Array.isArray(parsed.panel?.outline_mm) ? parsed.panel.outline_mm : null);
      return { kind: "polygon", outline_mm: parseOutlinePointsArray(rawPoints) };
    }
    return { kind: "polygon", outline_mm: parseOutlinePointsArray(parsed) };
  }
  if (trimmed.startsWith("M") || trimmed.startsWith("m")) {
    return { kind: "svg_path", svg_path: trimmed };
  }
  throw new Error("Supply a JSON polygon ([[x_mm, y_mm], …]), a closed SVG path starting with M/m (M … Z), or a single-path <svg> document.");
}

runOutlineBtn.addEventListener("click", async () => {
  clearError();
  invalidateOutline();
  const request = latestRequestByKind.outline;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const machine = document.getElementById("outlineMachine").value || "kniterate-7e";
    const defaults = PANEL_MACHINE_DEFAULTS[machine] || PANEL_MACHINE_DEFAULTS["kniterate-7e"];
    const isBrotherAyab = machine === "brother-kh930-ayab" || machine === "brother-kh270-ayab";
    const ageClass = document.getElementById("outlineAgeClass").value || "child3_to14";
    const name = document.getElementById("outlineName").value.trim() || "outline_panel";
    const wales = parseFiniteInput("outlineWales", "Wales / 100 mm");
    const courses = parseFiniteInput("outlineCourses", "Courses / 100 mm");
    if (wales <= 0 || courses <= 0) {
      throw new Error("Gauge wales and courses per 100 mm must be positive numbers.");
    }
    const rib = parseIntRange("outlineRib", "Rib Hem Courses", 0, 200);
    if (rib > 0 && isBrotherAyab) {
      throw new Error("This single-bed Brother profile cannot form a double-bed rib hem. Set Rib Hem Courses to 0 or choose a double-bed profile.");
    }
    const tolRaw = document.getElementById("outlineTolerance").value.trim();
    let toleranceMm;
    if (tolRaw) {
      toleranceMm = Number(tolRaw);
      if (!Number.isFinite(toleranceMm) || toleranceMm <= 0) {
        throw new Error("Edge Tolerance (mm) must be a positive finite number when supplied.");
      }
    }
    const texture = buildTextureSpec(outlineTextureEls(), defaults, {
      defaultSecondaryCarrier: isBrotherAyab ? "B" : "6",
    });
    const textureZone = parseOptionalTextureZone("outlineZoneStart", "outlineZoneEnd", texture);

    const outlineFile = document.getElementById("outlineFile").files[0] || null;
    let pointsText;
    if (outlineFile) {
      if (!Number.isSafeInteger(outlineFile.size) || outlineFile.size <= 0 || outlineFile.size > MAX_OUTLINE_INPUT_BYTES) {
        throw new Error("Outline file must be nonempty and no larger than 1 MiB.");
      }
      pendingOutlineRequests.add(request);
      cancelOutlineBtn.disabled = false;
      statusEl.textContent = "Reading local 2D outline file…";
      pointsText = await readSourceText(outlineFile);
      if (request !== latestRequestByKind.outline || !engineReady) return;
    } else {
      pointsText = document.getElementById("outlinePoints").value.trim();
      if (!pointsText) {
        throw new Error("Select a starting shape preset, enter [[x_mm, y_mm], …] vertices or an SVG path (M … Z), or load an outline file.");
      }
      if (new TextEncoder().encode(pointsText).length > MAX_OUTLINE_INPUT_BYTES) {
        throw new Error("Outline text exceeds the 1 MiB engine input limit.");
      }
      pendingOutlineRequests.add(request);
      cancelOutlineBtn.disabled = false;
    }
    const geometry = parseOutlineGeometryInput(pointsText);
    const payload = {
      machine,
      gauge: {
        wales_per_100mm: wales,
        courses_per_100mm: courses,
        needle_pitch_mm: defaults.needle_pitch_mm,
        yarn_tex: defaults.yarn_tex,
        relaxed_after_wash: Boolean(document.getElementById("outlineRelaxed").checked),
      },
      panel: {
        name,
        wearer_age_class: ageClass,
        ...(geometry.kind === "polygon" ? { outline_mm: geometry.outline_mm } : {}),
        rib_hem_courses: rib,
        cam_setting: defaults.cam_setting,
        yarn_id: "merino-200tex",
        carrier_id: defaults.carrier_id,
        has_hood_or_neck_drawstring: false,
        ...(toleranceMm !== undefined ? { tolerance_mm: toleranceMm } : {}),
      },
      ...(geometry.kind === "svg_path" ? { svg_path: geometry.svg_path } : {}),
      ...(texture ? { texture } : {}),
      ...(textureZone ? { texture_zone: textureZone } : {}),
    };
    if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_OUTLINE_INPUT_BYTES) {
      throw new Error("The encoded 2D outline request exceeds the 1 MiB engine budget.");
    }
    outlineContextByRequest.set(request, {
      machine,
      name,
      outline_mm: geometry.kind === "polygon" ? geometry.outline_mm : null,
      used_svg_path: geometry.kind === "svg_path",
    });
    statusEl.textContent = "Drafting custom 2D outline panel…";
    worker.postMessage({ type: "outline", request, payload });
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.outline) return;
    clearOutlineResult();
    statusEl.textContent = "Outline draft refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingOutlineRequests.delete(request);
    cancelOutlineBtn.disabled = pendingOutlineRequests.size === 0;
  }
});

useOutlineForExportBtn.addEventListener("click", () => {
  clearError();
  if (!latestOutlineKnit) {
    showError("Draft a 2D outline panel in Section 2b first before sending it to Section 4 export.");
    return;
  }
  handedOffExportPattern = { ...latestOutlineKnit };
  document.getElementById("exportPattern").value = "";
  document.getElementById("exportKind").value = "saved";
  if (handedOffExportPattern.machine && Object.hasOwn(PANEL_MACHINE_DEFAULTS, handedOffExportPattern.machine)) {
    document.getElementById("exportMachine").value = handedOffExportPattern.machine;
  }
  invalidateExport();
  selectExportMode();
  updateExportPatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffExportPattern.pattern_name} from Section 2b into Section 4 Export (saved pattern). Add swatch qualification or drape receipt if required, then verify and build ZIP.`;
});

useOutlineForDrapeBtn.addEventListener("click", () => {
  clearError();
  if (!latestOutlineKnit) {
    showError("Draft a 2D outline panel in Section 2b first before sending it to Section 5.");
    return;
  }
  handedOffDrapePattern = { ...latestOutlineKnit };
  document.getElementById("drapePattern").value = "";
  invalidateSurface();
  invalidateDrape();
  updateDrapePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDrapePattern.pattern_name} from Section 2b into Section 5. Preview the 3D stitch surface now, or supply material, measurements, and body model to simulate drape.`;
});

useOutlineForDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestOutlineKnit) {
    showError("Draft a 2D outline panel in Section 2b first before sending it to Section 6 yarn dyeing.");
    return;
  }
  handedOffDyePattern = {
    ...latestOutlineKnit,
    receipt_json: null,
    knitout_text: null,
    knit_machine: null,
    source_section: "Section 2b",
  };
  document.getElementById("dyePatternFile").value = "";
  document.getElementById("dyeDrapeReceiptFile").value = "";
  document.getElementById("dyeKnitoutFile").value = "";
  document.getElementById("dyeKnitMachine").value = "";
  document.getElementById("dyeYarnRun").value = "";
  document.getElementById("dyeMode").value = "auto";
  if (document.getElementById("dyeRegime").value === "regime3_inline_dancer") {
    document.getElementById("dyeRegime").value = "auto";
  }
  if (handedOffDyePattern.wearer_age_class) {
    document.getElementById("dyeAgeClass").value = handedOffDyePattern.wearer_age_class;
  }
  invalidateDye();
  selectDyeMode();
  updateDyePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDyePattern.pattern_name} from Section 2b into Section 6 Yarn Dyeing (mode: auto). Optimize to plan its stitch-mapped yarn dye schedule.`;
});

useOutlineForInspectBtn.addEventListener("click", () => {
  handoffPatternToInspect(latestOutlineKnit, "Section 2b");
});

for (const id of [
  "outlinePreset", "outlineName", "outlineMachine", "outlineAgeClass",
  "outlineWales", "outlineCourses", "outlineRib", "outlineTolerance", "outlineRelaxed",
  "outlineTexture", "outlineZoneStart", "outlineZoneEnd",
  "outlineSecondaryCarrier", "outlineSecondaryYarn", "outlineStripePrimary",
  "outlineStripeSecondary", "outlineFairIsleMotif", "outlineFairIsleTrapFloats",
  "outlinePoints", "outlineFile",
]) {
  const control = document.getElementById(id);
  const changed = () => {
    if (id === "outlinePreset") {
      applyOutlinePreset(control.value);
      document.getElementById("outlineFile").value = "";
    }
    if (id === "outlineFile" && control.files[0]) {
      document.getElementById("outlinePreset").value = "custom";
    }
    if (id === "outlinePoints") {
      document.getElementById("outlineFile").value = "";
      const presetEl = document.getElementById("outlinePreset");
      const presetText = outlinePresetText(presetEl.value);
      if (presetText !== null && control.value.trim() !== presetText) {
        presetEl.value = "custom";
      }
    }
    if (id === "outlineTexture") updateTextureUi(outlineTextureEls());
    invalidateOutline();
  };
  control.addEventListener("input", changed);
  control.addEventListener("change", changed);
}

runPulloverBtn.addEventListener("click", async () => {
  clearError();
  invalidatePullover();
  const request = latestRequestByKind.pullover;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const machine = document.getElementById("pulloverMachine").value;
    const defaults = PANEL_MACHINE_DEFAULTS[machine] || PANEL_MACHINE_DEFAULTS["hand-knit"];
    const chest = parseFiniteInput("pulloverChest", "Chest Girth (mm)");
    const hem = parseFiniteInput("pulloverHem", "Hem Girth (mm)");
    const bodyLength = parseFiniteInput("pulloverBodyLength", "Body Length (mm)");
    const armhole = parseFiniteInput("pulloverArmhole", "Armhole Depth (mm)");
    const sleeveLength = parseFiniteInput("pulloverSleeveLength", "Sleeve Length (mm)");
    const cuff = parseFiniteInput("pulloverCuff", "Cuff Girth (mm)");
    const neckWidth = parseFiniteInput("pulloverNeckWidth", "Neck Width (mm)");
    const frontNeckDepth = parseFiniteInput("pulloverFrontNeckDepth", "Front Neck Drop (mm)");
    const backNeckDepth = parseFiniteInput("pulloverBackNeckDepth", "Back Neck Drop (mm)");
    const seamTol = parseFiniteInput("pulloverSeamTolerance", "Max Seam Mismatch (mm)");
    if (chest <= 0 || hem <= 0 || bodyLength <= 0 || armhole <= 0 || sleeveLength <= 0 || cuff <= 0 || neckWidth <= 0) {
      throw new Error("Pullover dimensions must be positive numbers.");
    }
    if (frontNeckDepth < 0 || backNeckDepth < 0) {
      throw new Error("Front and back neck drops cannot be negative.");
    }
    if (seamTol < 0) {
      throw new Error("Max Seam Mismatch (mm) cannot be negative.");
    }
    const bodyRib = parseIntRange("pulloverBodyRib", "Body Rib Courses", 0, 40);
    const cuffRib = parseIntRange("pulloverCuffRib", "Cuff Rib Courses", 0, 40);
    const pulloverRibKind = document.getElementById("pulloverRibKind").value || "rib_1x1";
    if (!["rib_1x1", "rib_2x2", "garter", "seed"].includes(pulloverRibKind)) {
      throw new Error("Border Rib Kind must be rib_1x1, rib_2x2, garter, or seed.");
    }
    const defaultPulloverSecondary =
      (frontNeckDepth > 0 || backNeckDepth > 0) && defaults.secondary_carrier_id === "2"
        ? "3"
        : defaults.secondary_carrier_id;
    const bodyTexture = buildTextureSpec(pulloverTextureEls(), defaults, {
      defaultSecondaryCarrier: defaultPulloverSecondary,
    });
    const qualFile = document.getElementById("pulloverQualification").files[0];
    const manualGauge = qualFile ? null : readDraftGauge("pullover", defaults.needle_pitch_mm);
    const drapeReceiptsFile = document.getElementById("pulloverDrapeReceipts").files[0];
    const pulloverFiles = [qualFile, drapeReceiptsFile].filter(Boolean);
    if (pulloverFiles.some((file) => !Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_EXPORT_INPUT_BYTES) ||
        pulloverFiles.reduce((total, file) => total + file.size, 0) > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("Pullover qualification and drape receipts files must be nonempty and together fit the 4 MiB budget.");
    }
    const materialSha256 = document.getElementById("pulloverMaterialSha256").value.trim();
    const created = document.getElementById("pulloverCreated").value;
    if (materialSha256 && !/^[0-9a-fA-F]{64}$/.test(materialSha256)) {
      throw new Error("Source Material SHA-256 must contain exactly 64 hexadecimal characters.");
    }
    pendingPulloverRequests.add(request);
    cancelPulloverBtn.disabled = false;
    statusEl.textContent = "Reading pullover qualification and drape receipts…";
    const [qualificationJson, drapeReceiptsJson] = await Promise.all([
      qualFile ? readSourceText(qualFile) : Promise.resolve(undefined),
      drapeReceiptsFile ? readSourceText(drapeReceiptsFile) : Promise.resolve(undefined),
    ]);
    if (request !== latestRequestByKind.pullover || !engineReady) return;
    // Read-only inspection aligns drafted gauge/cam/lot to the supplied qualification while
    // forwarding the exact raw `qualificationJson` text untouched across the WASM boundary.
    let gauge = manualGauge;
    let camSetting = defaults.cam_setting;
    let yarnId = "workbench-yarn";
    if (qualFile) {
      let parsedQual;
      try {
        parsedQual = JSON.parse(qualificationJson);
      } catch {
        throw new Error("Swatch qualification must contain valid JSON.");
      }
      if (!parsedQual || typeof parsedQual !== "object" || Array.isArray(parsedQual) ||
          !Number.isFinite(parsedQual.wales_per_100mm) || parsedQual.wales_per_100mm <= 0 ||
          !Number.isFinite(parsedQual.courses_per_100mm) || parsedQual.courses_per_100mm <= 0 ||
          !Number.isFinite(parsedQual.cam_stitch_setting) ||
          typeof parsedQual.yarn_lot_id !== "string" || !parsedQual.yarn_lot_id.trim()) {
        throw new Error("Swatch qualification must supply positive stitch and row gauge, a finite cam setting, and a yarn lot ID.");
      }
      gauge = {
        wales_per_100mm: parsedQual.wales_per_100mm,
        courses_per_100mm: parsedQual.courses_per_100mm,
        needle_pitch_mm: defaults.needle_pitch_mm,
        relaxed_after_wash: parsedQual.was_washed_and_blocked === true,
      };
      for (const key of ["yarn_tex", "thickness_mm"]) {
        if (parsedQual[key] === undefined || parsedQual[key] === null) continue;
        if (!Number.isFinite(parsedQual[key]) || parsedQual[key] <= 0) {
          throw new Error(`Swatch qualification ${key} must be positive and finite when supplied.`);
        }
        gauge[key] = parsedQual[key];
      }
      camSetting = parsedQual.cam_stitch_setting;
      yarnId = parsedQual.yarn_lot_id;
    }
    const payload = {
      machine,
      spec: {
        name: "workbench_seamed_pullover",
        wearer_age_class: document.getElementById("pulloverAgeClass").value,
        chest_girth_mm: chest,
        hem_girth_mm: hem,
        body_length_mm: bodyLength,
        armhole_depth_mm: armhole,
        sleeve_length_mm: sleeveLength,
        cuff_girth_mm: cuff,
        neck_width_mm: neckWidth,
        front_neck_depth_mm: frontNeckDepth,
        back_neck_depth_mm: backNeckDepth,
        body_rib_courses: bodyRib,
        cuff_rib_courses: cuffRib,
        ...(pulloverRibKind !== "rib_1x1" ? { rib_kind: pulloverRibKind } : {}),
        ...(bodyTexture ? { body_texture: bodyTexture } : {}),
        cam_setting: camSetting,
        yarn_id: yarnId,
        carrier_id: defaults.carrier_id,
        max_seam_length_mismatch_mm: seamTol,
        has_hood_or_neck_drawstring: false,
      },
      gauge,
      ...(qualFile ? { qualification_json: qualificationJson } : {}),
      ...(drapeReceiptsFile ? { drape_receipts_json: drapeReceiptsJson } : {}),
      ...(materialSha256 ? { material_sha256: materialSha256 } : {}),
      ...(created ? { created } : {}),
    };
    if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The encoded pullover request exceeds the 4 MiB budget.");
    }
    statusEl.textContent = "Drafting, seam-checking, and packaging four-piece pullover ZIP…";
    worker.postMessage({ type: "pullover", request, payload });
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.pullover) return;
    clearPulloverResult();
    statusEl.textContent = "Pullover refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingPulloverRequests.delete(request);
    cancelPulloverBtn.disabled = pendingPulloverRequests.size === 0;
  }
});

for (const id of [
  "pulloverMachine",
  "pulloverAgeClass",
  "pulloverChest",
  "pulloverHem",
  "pulloverBodyLength",
  "pulloverArmhole",
  "pulloverSleeveLength",
  "pulloverCuff",
  "pulloverNeckWidth",
  "pulloverFrontNeckDepth",
  "pulloverBackNeckDepth",
  "pulloverBodyRib",
  "pulloverCuffRib",
  "pulloverRibKind",
  "pulloverTexture",
  "pulloverSecondaryCarrier",
  "pulloverSecondaryYarn",
  "pulloverStripePrimary",
  "pulloverStripeSecondary",
  "pulloverFairIsleMotif",
  "pulloverFairIsleTrapFloats",
  "pulloverSeamTolerance",
  "pulloverGaugeWales",
  "pulloverGaugeCourses",
  "pulloverGaugeYarnTex",
  "pulloverGaugeThickness",
  "pulloverGaugeRelaxed",
  "pulloverQualification",
  "pulloverDrapeReceipts",
  "pulloverMaterialSha256",
  "pulloverCreated",
]) {
  const input = document.getElementById(id);
  const changed = () => {
    if (id.startsWith("pulloverGauge")) editedDraftGauges.add("pullover");
    if (id === "pulloverMachine") applyDraftGaugePrior("pullover");
    if (id === "pulloverTexture") updateTextureUi(pulloverTextureEls());
    if (id === "pulloverQualification") syncDraftGaugeControls("pullover");
    invalidatePullover();
    clearError();
    statusEl.textContent = engineReady
      ? "Pullover inputs changed. Run again to package current downloads."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

runExportBtn.addEventListener("click", async () => {
  clearError();
  // Re-exporting the returned immutable pattern must not retire the drape that
  // supplied it. Changes to the original pattern sources still cascade normally.
  invalidateExport({ preserveDrapeInput: usesDrapedExportPattern() });
  const request = latestRequestByKind.export;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const kind = document.getElementById("exportKind").value || "saved";
    if (!["saved", "shape", "measured"].includes(kind)) throw new Error("Choose a supported starting point.");
    const machine = document.getElementById("exportMachine").value;
    const requiredFile = (id, label) => {
      const file = document.getElementById(id).files[0];
      if (!file) throw new Error(`Choose ${label}.`);
      return file;
    };
    // Freeze authored choices before any asynchronous source read.
    const guidedDesign = kind === "measured" && bodyDesignMode() === "guided"
      ? guidedBodyDesignText()
      : null;
    const qualification = document.getElementById("exportQualification").files[0];
    const snapshotQualificationJson = qualification ? null : (handedOffSwatchQualification?.qualification_json ?? null);
    const hasQualification = Boolean(qualification || snapshotQualificationJson);
    const drapeReceipt = document.getElementById("exportDrapeReceipt").files[0];
    const shapeMode = kind === "shape" ? shapeDesignMode() : null;
    const shapeChoices = shapeMode === "guided" ? guidedShapeChoices(machine, hasQualification) : null;
    const shapeGaugeFile = shapeMode === "file" ? document.getElementById("exportShapeGauge").files[0] : null;
    const useHandedOffPattern = kind === "saved" &&
      !document.getElementById("exportPattern").files[0] && handedOffExportPattern !== null;
    const snapshotPatternJson = useHandedOffPattern ? handedOffExportPattern.pattern_json : null;
    const snapshotPatternSection = useHandedOffPattern
      ? (handedOffExportPattern.source_pattern_section ?? handedOffExportPattern.source_section)
      : null;
    const snapshotDrapeReceiptJson = useHandedOffPattern && !drapeReceipt
      ? (handedOffExportPattern.receipt_json ?? null)
      : null;
    const useHandedOffShell = kind === "shape" && handedOffShell !== null;
    const snapshotShellJson = useHandedOffShell ? handedOffShell.shell_json : null;
    const sources = kind === "saved"
      ? (useHandedOffPattern
        ? {}
        : { pattern_json: requiredFile("exportPattern", "a saved pattern JSON file (or hand one off from Section 2)") })
      : kind === "shape"
        ? {
          ...(useHandedOffShell ? {} : { shell_json: requiredFile("exportShell", "a 3D shell JSON file (or hand one off from Section 8)") }),
          ...(shapeMode === "file" ? { config: requiredFile("exportShapeConfig", "shaping choices JSON") } : {}),
          ...(shapeGaugeFile ? { gauge: shapeGaugeFile } : {}),
        }
        : {
          ...(guidedDesign === null ? { input_json: requiredFile("exportBodyDesign", "a garment design JSON file") } : {}),
          measurements_json: requiredFile("exportMeasurements", "a measurements JSON file"),
        };
    const { fit: bodyFit, model } = kind === "measured" ? bodySources("export") : {};
    if (Boolean(bodyFit) !== Boolean(model)) {
      throw new Error("An accepted body report requires its matching body model, and vice versa.");
    }
    if (model && (!Number.isSafeInteger(model.size) || model.size <= 0 || model.size > MAX_ANNY_MODEL_BYTES)) {
      throw new Error("The body model must be a nonempty file no larger than 512 MiB.");
    }
    if (bodyFit) sources.body_fit_json = bodyFit;
    if (qualification) sources.qualification_json = qualification;
    if (drapeReceipt) sources.drape_receipt_json = drapeReceipt;
    const limit = kind === "saved" ? MAX_EXPORT_INPUT_BYTES : MAX_DRAFT_INPUT_BYTES;
    const encoder = new TextEncoder();
    const handedOffBytes =
      (guidedDesign !== null ? encoder.encode(guidedDesign).byteLength : 0) +
      (shapeChoices !== null ? encoder.encode(JSON.stringify(shapeChoices)).byteLength : 0) +
      (snapshotQualificationJson !== null ? encoder.encode(snapshotQualificationJson).byteLength : 0) +
      (snapshotPatternJson !== null ? encoder.encode(snapshotPatternJson).byteLength : 0) +
      (snapshotDrapeReceiptJson !== null ? encoder.encode(snapshotDrapeReceiptJson).byteLength : 0) +
      (snapshotShellJson !== null ? encoder.encode(snapshotShellJson).byteLength : 0);
    const files = Object.values(sources);
    if (files.some((file) => !Number.isSafeInteger(file.size) || file.size < 0) ||
        files.reduce((total, file) => total + file.size, handedOffBytes) > limit) {
      throw new Error(`Source and evidence files exceed the combined ${limit / (1024 * 1024)} MiB budget.`);
    }
    const materialSha256 = document.getElementById("exportMaterialSha256").value.trim();
    const created = document.getElementById("exportCreated").value;
    if (materialSha256 && !/^[0-9a-fA-F]{64}$/.test(materialSha256)) {
      throw new Error("Source Material SHA-256 must contain exactly 64 hexadecimal characters.");
    }
    pendingExportRequests.add(request);
    statusEl.textContent = "Reading local pattern and evidence files…";
    cancelExportBtn.disabled = false;
    // Original shell, measurement, accepted-body and sealed-evidence texts stay unchanged.
    const texts = Object.fromEntries(await Promise.all(
      Object.entries(sources).map(async ([name, file]) => [name, await readSourceText(file)]),
    ));
    if (request !== latestRequestByKind.export || !engineReady) return;
    const payload = {
      ...(kind === "measured" ? {} : { machine }),
      ...texts,
      ...(shapeChoices !== null ? shapeChoices : {}),
      ...(snapshotQualificationJson !== null ? { qualification_json: snapshotQualificationJson } : {}),
      ...(guidedDesign !== null ? { input_json: guidedDesign } : {}),
      ...(snapshotPatternJson !== null ? { pattern_json: snapshotPatternJson } : {}),
      ...(snapshotDrapeReceiptJson !== null ? { drape_receipt_json: snapshotDrapeReceiptJson } : {}),
      ...(snapshotShellJson !== null ? { shell_json: snapshotShellJson } : {}),
      ...(materialSha256 ? { material_sha256: materialSha256 } : {}),
      ...(created ? { created } : {}),
    };
    if (shapeMode === "file") {
      payload.config = JSON.parse(texts.config);
      if (shapeGaugeFile) payload.gauge = JSON.parse(texts.gauge);
    } else if (shapeChoices !== null && hasQualification) {
      let parsedQualification;
      try {
        parsedQualification = JSON.parse(payload.qualification_json);
      } catch {
        throw new Error("Swatch qualification must contain valid JSON.");
      }
      if (!parsedQualification || typeof parsedQualification !== "object" || Array.isArray(parsedQualification) ||
          typeof parsedQualification.yarn_lot_id !== "string" || !parsedQualification.yarn_lot_id.trim() ||
          !Number.isFinite(parsedQualification.cam_stitch_setting)) {
        throw new Error("Swatch qualification must supply a yarn lot ID and finite cam setting.");
      }
      payload.config = {
        ...shapeChoices.config,
        yarn_id: parsedQualification.yarn_lot_id,
        cam_setting: parsedQualification.cam_stitch_setting,
      };
    }
    // JSON string escaping also counts against the WASM request's UTF-8 byte budget.
    if (encoder.encode(JSON.stringify(payload)).byteLength > limit) {
      throw new Error(`The encoded source and evidence request exceeds the ${limit / (1024 * 1024)} MiB budget.`);
    }
    const modelBytes = model ? new Uint8Array(await model.arrayBuffer()) : null;
    if (request !== latestRequestByKind.export || !engineReady) return;
    exportPatternByRequest.set(request, {
      kind,
      saved_pattern_json: kind === "saved" ? (snapshotPatternJson ?? texts.pattern_json) : null,
      source_pattern_section: kind === "measured" && photoBody ? "Photo" : snapshotPatternSection,
      body_design_json: kind === "measured" ? payload.input_json : null,
    });
    statusEl.textContent = "Verifying the saved pattern and building local export artifacts…";
    worker.postMessage({
      type: kind === "saved" ? "export" : kind, request, payload,
      ...(modelBytes ? { model_bytes: modelBytes } : {}),
    }, modelBytes ? [modelBytes.buffer] : []);
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.export) return;
    clearExportResult();
    statusEl.textContent = "Export refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingExportRequests.delete(request);
    cancelExportBtn.disabled = pendingExportRequests.size === 0;
  }
});

useExportedForDrapeBtn.addEventListener("click", () => {
  clearError();
  if (!latestExportedKnit) {
    showError("Draft or verify a knit pattern in Section 4 first before sending it to Section 5 drape.");
    return;
  }
  handedOffDrapePattern = { ...latestExportedKnit };
  document.getElementById("drapePattern").value = "";
  invalidateSurface();
  invalidateDrape();
  updateDrapePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDrapePattern.pattern_name} from Section 4 into Section 5. Preview the 3D stitch surface now, or supply material, measurements, and body model to simulate drape.`;
});

useExportedForDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestExportedKnit) {
    showError("Draft or verify a knit pattern in Section 4 first before sending it to Section 6 yarn dyeing.");
    return;
  }
  handedOffDyePattern = {
    ...latestExportedKnit,
    receipt_json: null,
    knitout_text: null,
    knit_machine: null,
    source_section: "Section 4",
  };
  document.getElementById("dyePatternFile").value = "";
  document.getElementById("dyeDrapeReceiptFile").value = "";
  document.getElementById("dyeKnitoutFile").value = "";
  document.getElementById("dyeKnitMachine").value = "";
  document.getElementById("dyeYarnRun").value = "";
  document.getElementById("dyeMode").value = "auto";
  if (document.getElementById("dyeRegime").value === "regime3_inline_dancer") {
    document.getElementById("dyeRegime").value = "auto";
  }
  if (handedOffDyePattern.wearer_age_class) {
    document.getElementById("dyeAgeClass").value = handedOffDyePattern.wearer_age_class;
  }
  invalidateDye();
  selectDyeMode();
  updateDyePatternHandoffUi();
  statusEl.textContent =
    `Loaded ${handedOffDyePattern.pattern_name} from Section 4 into Section 6 Yarn Dyeing (mode: auto). Optimize to plan its stitch-mapped yarn dye schedule.`;
});

useExportedForInspectBtn.addEventListener("click", () => {
  handoffPatternToInspect(latestExportedKnit, "Section 4");
});

for (const id of [
  "exportKind", "exportMachine", "exportPattern", "exportQualification", "exportDrapeReceipt", "exportMaterialSha256", "exportCreated",
  "exportShell", "exportShapeConfig", "exportShapeGauge", "exportBodyDesign", "exportMeasurements", "exportBodyFit", "exportBodyModel", "exportPhotoConsent",
  "exportShapeMode", "shapeName", "shapeAgeClass", "shapeYarn", "shapeCarrier", "shapeCam", "shapeMaxIdtFlips", "shapeDrawstring",
  "shapeGaugeMode", "shapeGaugeWales", "shapeGaugeCourses", "shapeGaugeYarnTex", "shapeGaugeThickness", "shapeGaugeRelaxed",
]) {
  const input = document.getElementById(id);
  const changed = () => {
    const preserveDrapeInput = usesDrapedExportPattern() && [
      "exportMachine", "exportQualification", "exportDrapeReceipt", "exportMaterialSha256", "exportCreated",
    ].includes(id);
    if (id === "exportPattern") clearExportPatternHandoff();
    if (id === "exportMeasurements") resetPhotoConsent("export");
    if (id === "exportShell") clearShellHandoff();
    if (id === "exportQualification") clearExportQualificationHandoff();
    if (id === "shapeCarrier" || id === "shapeCam") editedShapeSettings.add(id);
    if (id === "exportMachine") applyShapeMachineDefaults();
    invalidateExport({ preserveDrapeInput });
    selectExportMode();
    clearError();
    statusEl.textContent = engineReady
      ? "Export inputs changed. Verify again to generate current downloads."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

const bodyDesignInputIds = [
  "exportBodyDesignMode",
  ...[...BODY_KNIT_FIELDS.common, ...BODY_KNIT_FIELDS.gauge].map((field) => `bodyDesign_${field}`),
  ...["pullover", "beanie", "trousers"].flatMap((family) =>
    BODY_KNIT_FIELDS[family].map((field) => `bodyDesign_${family}_${field}`)),
];
for (const id of bodyDesignInputIds) {
  const changed = () => {
    invalidateBodyDesign();
    clearError();
    statusEl.textContent = engineReady
      ? "Design changed. Build again to review the current garment."
      : "Waiting for the local engine…";
  };
  document.getElementById(id).addEventListener("input", changed);
  document.getElementById(id).addEventListener("change", changed);
}

document.getElementById("bodyDesignUseMachinePitch").addEventListener("click", () => {
  clearError();
  const machine = document.getElementById("bodyDesign_machine").value.trim();
  const aliases = {
    hand: "hand-knit", kniterate: "kniterate-7e",
    "brother-kh930": "brother-kh930-ayab", kh930: "brother-kh930-ayab",
    "brother-kh270": "brother-kh270-ayab", kh270: "brother-kh270-ayab",
    "shima-12e": "shima-seiki-12e-handoff", shima: "shima-seiki-12e-handoff",
    "stoll-12e": "stoll-12e-handoff", stoll: "stoll-12e-handoff",
  };
  const custom = /^hand-knit-([1-9]\d?(?:\.\d)?)mm$/.exec(machine);
  const pitch = PANEL_MACHINE_DEFAULTS[aliases[machine] || machine]?.needle_pitch_mm ??
    (custom ? Number(custom[1]) : NaN);
  if (!Number.isFinite(pitch) || pitch < 1 || pitch > 25) {
    showError("Choose a listed machine or a hand-knit pitch from 1 to 25 mm.");
    return;
  }
  document.getElementById("bodyDesign_needle_pitch_mm").value = String(pitch);
  invalidateBodyDesign();
  statusEl.textContent = "Needle pitch copied from the machine profile. Your measured gauge is unchanged.";
});

document.getElementById("saveBodyDesign").addEventListener("click", () => {
  clearError();
  const downloads = document.getElementById("bodyDesignDownloads");
  clearDownloads(downloads);
  try {
    const source = guidedBodyDesignText();
    makeDownload(downloads, "design.json", source, "application/json");
    statusEl.textContent = "Design JSON prepared. Build the garment to check measurements, shaping and qualification.";
  } catch (error) {
    showError(String(error?.message || error));
  }
});

clearExportPatternHandoffBtn.addEventListener("click", () => {
  const preserveDrapeInput = usesDrapedExportPattern();
  const clearedSource = handedOffExportPattern?.source_section
    ? `${handedOffExportPattern.source_section} knit pattern`
    : "knit pattern";
  clearExportPatternHandoff();
  invalidateExport({ preserveDrapeInput });
  clearError();
  statusEl.textContent = engineReady
    ? `Cleared ${clearedSource} handoff. Choose a local Pattern JSON file to verify and export.`
    : "Waiting for the local engine…";
});

clearExportDrapeReceiptHandoffBtn.addEventListener("click", () => {
  const preserveDrapeInput = usesDrapedExportPattern();
  if (handedOffExportPattern?.source_section === "Section 5") {
    handedOffExportPattern.receipt_json = null;
  }
  updateExportDrapeReceiptHandoffUi();
  invalidateExport({ preserveDrapeInput });
  clearError();
  statusEl.textContent = engineReady
    ? "Cleared the returned Section 5 drape receipt. Any selected local receipt remains available for native verification."
    : "Waiting for the local engine…";
});

clearShellHandoffBtn.addEventListener("click", () => {
  clearShellHandoff();
  invalidateExport();
  clearError();
  statusEl.textContent = engineReady
    ? "Cleared Section 8 shell handoff. Choose a local 3D Shell JSON file or extract a shell."
    : "Waiting for the local engine…";
});

function cancelCurrentWork() {
  pendingOutlineRequests.clear();
  pendingPulloverRequests.clear();
  pendingExportRequests.clear();
  pendingSurfaceRequests.clear();
  pendingDrapeRequests.clear();
  pendingDyeRequests.clear();
  cancelDyeBtn.disabled = true;
  pendingDyeExportRequests.clear();
  pendingShellRequests.clear();
  pendingInspectRequests.clear();
  invalidateOutline();
  invalidateExport();
  invalidatePullover();
  invalidateSurface();
  invalidateDrape();
  invalidateDyeExport();
  invalidateShell();
  invalidateInspect();
  for (const kind of ["swatch", "panel", "dye"]) latestRequestByKind[kind] = ++reqId;
  targetByRequest.clear();
  swatchContextByRequest.clear();
  panelContextByRequest.clear();
  worker?.terminate();
  worker = null;
  engineReady = false;
  for (const button of [runSwatchBtn, runPanelBtn, runOutlineBtn, runPulloverBtn, runExportBtn, runSurfaceBtn, runDrapeBtn, runDyeBtn, runDyeExportBtn, runShellBtn, runInspectBtn]) {
    button.disabled = true;
  }
  clearError();
  statusEl.textContent = "Cancelled. Restarting the local engine…";
  startWorker();
}

cancelOutlineBtn.addEventListener("click", cancelCurrentWork);
cancelPulloverBtn.addEventListener("click", cancelCurrentWork);
cancelExportBtn.addEventListener("click", cancelCurrentWork);
cancelDrapeBtn.addEventListener("click", cancelCurrentWork);
cancelDyeBtn.addEventListener("click", cancelCurrentWork);
cancelDyeExportBtn.addEventListener("click", cancelCurrentWork);
cancelShellBtn.addEventListener("click", cancelCurrentWork);
cancelInspectBtn.addEventListener("click", cancelCurrentWork);

runSurfaceBtn.addEventListener("click", async () => {
  clearError();
  invalidateSurface();
  const request = latestRequestByKind.surface;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const patternFile = document.getElementById("drapePattern").files[0] || null;
    const snapshotPattern = (!patternFile && handedOffDrapePattern) ? { ...handedOffDrapePattern } : null;
    if (!patternFile && !snapshotPattern) {
      throw new Error("Choose a saved knit pattern (or hand one off from Section 2 or Section 4).");
    }
    let patternJson;
    if (patternFile) {
      if (!Number.isSafeInteger(patternFile.size) || patternFile.size <= 0 || patternFile.size > 16 * 1024 * 1024) {
        throw new Error("The knit pattern JSON must be a nonempty file no larger than 16 MiB.");
      }
      pendingSurfaceRequests.add(request);
      syncCancelDrapeBtn();
      statusEl.textContent = "Reading local knit pattern…";
      patternJson = await readSourceText(patternFile);
      if (request !== latestRequestByKind.surface || !engineReady) return;
    } else {
      patternJson = snapshotPattern.pattern_json;
      const patternBytes = new TextEncoder().encode(patternJson).byteLength;
      if (patternBytes <= 0 || patternBytes > 16 * 1024 * 1024) {
        throw new Error("The handed-off knit pattern JSON must be nonempty and no larger than 16 MiB.");
      }
      pendingSurfaceRequests.add(request);
      syncCancelDrapeBtn();
    }
    const payload = { pattern_json: patternJson };
    if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_DRAPE_INPUT_BYTES) {
      throw new Error("The encoded knit surface request exceeds 32 MiB.");
    }
    statusEl.textContent = "Building the source-bound 3D stitch-centre surface…";
    worker.postMessage({ type: "surface", request, payload });
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.surface) return;
    clearSurfaceResult();
    statusEl.textContent = "3D stitch surface refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingSurfaceRequests.delete(request);
    syncCancelDrapeBtn();
  }
});

runDrapeBtn.addEventListener("click", async () => {
  clearError();
  invalidateDrape();
  const request = latestRequestByKind.drape;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const requiredFile = (id, label) => {
      const file = document.getElementById(id).files[0];
      if (!file) throw new Error(`Choose ${label}.`);
      return file;
    };
    const patternFile = document.getElementById("drapePattern").files[0] || null;
    const snapshotDrapePattern = (!patternFile && handedOffDrapePattern) ? { ...handedOffDrapePattern } : null;
    if (!patternFile && !snapshotDrapePattern) {
      throw new Error("Choose a saved knit pattern (or hand one off from Section 2 or Section 4).");
    }
    const sources = {
      ...(patternFile ? { pattern_json: patternFile } : {}),
      material_json: requiredFile("drapeMaterial", "a material selection"),
      measurements_json: requiredFile("drapeMeasurements", "original measurements"),
    };
    const { fit, model } = bodySources("drape");
    if (fit) sources.body_fit_json = fit;
    if (!model) throw new Error("Choose a body model.");
    if (!Number.isSafeInteger(model.size) || model.size <= 0 || model.size > 256 * 1024 * 1024) {
      throw new Error("The body model must be a nonempty file no larger than 256 MiB.");
    }
    const handedOffPatternBytes = snapshotDrapePattern
      ? new TextEncoder().encode(snapshotDrapePattern.pattern_json).byteLength
      : 0;
    const files = Object.values(sources);
    if ((snapshotDrapePattern && (handedOffPatternBytes <= 0 || handedOffPatternBytes > 16 * 1024 * 1024)) ||
        files.some((file) => !Number.isSafeInteger(file.size) || file.size <= 0 || file.size > 16 * 1024 * 1024) ||
        files.reduce((total, file) => total + file.size, handedOffPatternBytes) > MAX_DRAPE_INPUT_BYTES) {
      throw new Error("Drape sources must each fit 16 MiB and together fit 32 MiB.");
    }
    const newtonChoice = document.getElementById("drapeNewtonStrategy").value || "projected_newton";
    let newtonStrategy;
    let useNedo = false;
    let expectedNedoWeightsRequest = 0;
    if (newtonChoice === "projected_newton") {
      newtonStrategy = undefined;
    } else if (newtonChoice === "adaptive_ilu") {
      newtonStrategy = { kind: "adaptive_ilu", pcg_iters: 64, max_shifts: 4 };
    } else if (newtonChoice === "trust_region_steihaug") {
      newtonStrategy = {
        kind: "trust_region_steihaug",
        initial_radius: 0.05,
        max_radius: 0.5,
        min_radius: 1e-12,
        cg_iters: 0,
      };
    } else if (newtonChoice === "nedo" || newtonChoice === "nedo_fixed") {
      const nedoIterations = parseIntRange("drapeNedoIterations", "NeDO Iterations", 1, 128);
      if (!nedoWeightsSummary || !nedoWeightsRequest) {
        throw new Error("Load a validated local .ftxnedo or .nedo NeDO weights file before draping with NeDO.");
      }
      useNedo = true;
      expectedNedoWeightsRequest = nedoWeightsRequest;
      newtonStrategy = {
        kind: "nedo",
        iterations: nedoIterations,
        polish: newtonChoice === "nedo_fixed" ? "fixed_iterations" : "projected_newton",
        truncation: "dat",
        inertial_predictor: true,
        monotone_guard: true,
      };
    } else {
      throw new Error("Choose a supported Newton strategy (projected_newton, adaptive_ilu, trust_region_steihaug, nedo, or nedo_fixed).");
    }
    const integratorChoice = document.getElementById("drapeIntegrator").value || "implicit_euler";
    let integrator;
    if (integratorChoice === "implicit_euler") {
      integrator = undefined;
    } else if (integratorChoice === "generalized_alpha") {
      const rhoInf = parseFiniteInput("drapeRhoInf", "Generalized-α ρ∞");
      if (rhoInf < 0 || rhoInf > 1) {
        throw new Error("Generalized-α ρ∞ must be between 0 and 1.");
      }
      integrator = { kind: "generalized_alpha", rho_inf: rhoInf };
    } else {
      throw new Error("Choose a supported time integrator (implicit_euler or generalized_alpha).");
    }
    const bendingModel = document.getElementById("drapeBendingModel").value || "quadratic";
    if (!["quadratic", "discrete_shells"].includes(bendingModel)) {
      throw new Error("Choose a supported bending model (quadratic or discrete_shells).");
    }
    const airDrag = Boolean(document.getElementById("drapeAirDrag").checked);
    const rayleighMembrane = parseFiniteInput("drapeRayleighMembraneS", "Rayleigh Membrane Damping (s)");
    const rayleighBending = parseFiniteInput("drapeRayleighBendingS", "Rayleigh Bending Damping (s)");
    if (rayleighMembrane < 0 || rayleighBending < 0) {
      throw new Error("Rayleigh damping time constants cannot be negative.");
    }
    const damping = (airDrag || rayleighMembrane > 0 || rayleighBending > 0)
      ? {
        ...(airDrag ? { air_drag: { ...DEFAULT_AIR_DRAG } } : {}),
        ...(rayleighMembrane > 0 ? { rayleigh_membrane_s: rayleighMembrane } : {}),
        ...(rayleighBending > 0 ? { rayleigh_bending_s: rayleighBending } : {}),
      }
      : undefined;
    const settings = {
      sew_steps: parseIntRange("drapeSewSteps", "Preparation Steps", 0, 512),
      drape_steps: parseIntRange("drapeGravitySteps", "Gravity Steps", 0, 512),
      max_settle_steps: parseIntRange("drapeSettleSteps", "Extra Settling Steps", 0, 256),
      step_s: parseFiniteInput("drapeStep", "Seconds per Step"),
      newton_tolerance_m_s: parseFiniteInput("drapeTolerance", "Newton Correction Tolerance"),
      self_contact: document.getElementById("drapeSelfContact").value === "true",
      ...(newtonStrategy !== undefined ? { newton_strategy: newtonStrategy } : {}),
      ...(integrator !== undefined ? { integrator } : {}),
      ...(bendingModel !== "quadratic" ? { bending_model: bendingModel } : {}),
      ...(damping !== undefined ? { damping } : {}),
      ...(document.getElementById("drapeAdaptiveBarrier").checked
        ? { adaptive_barrier: { ...DEFAULT_ADAPTIVE_BARRIER } }
        : {}),
      ...(document.getElementById("drapeTimeSubdivision").checked
        ? { time_subdivision: true }
        : {}),
    };
    const steps = settings.sew_steps + settings.drape_steps + settings.max_settle_steps;
    if (settings.sew_steps + settings.drape_steps < 6 || steps > 512) {
      throw new Error("The complete drape schedule needs at least six preparation-plus-gravity steps and at most 512 steps altogether.");
    }
    if (settings.step_s <= 0 || settings.step_s > 0.1 || settings.newton_tolerance_m_s <= 0) {
      throw new Error("Step duration must be positive and at most 0.1 s; Newton tolerance must be positive.");
    }
    const arm = parseFiniteInput("drapeArm", "Arm Abduction");
    if (arm < 0 || arm > 90) throw new Error("Arm abduction must be between 0 and 90 degrees.");
    const skinning = document.getElementById("drapeSkinning").value || "lbs";
    if (!["lbs", "dqs"].includes(skinning)) throw new Error("Choose a supported body skinning mode (lbs or dqs).");
    const handCollider = document.getElementById("drapeHands").value || "wrist";
    if (!["wrist", "convex", "palm", "knuckle", "full"].includes(handCollider)) {
      throw new Error("Choose a supported hand collider (wrist, convex, palm, knuckle, or full).");
    }
    const footCollider = document.getElementById("drapeFeet")?.value || "ankle";
    if (!["ankle", "convex"].includes(footCollider)) {
      throw new Error("Choose a supported foot collider (ankle or convex).");
    }
    const patch = document.getElementById("drapePatch").value;
    if (!["", "all", "boundary", "selvedge"].includes(patch)) throw new Error("Choose a supported patch report.");
    const patchRung1 = document.getElementById("drapePatchRung1").value;
    if (!["", "all", "boundary", "selvedge", "cable"].includes(patchRung1)) {
      throw new Error("Choose a supported Rung-1 local yarn patch zoom zone.");
    }
    pendingDrapeRequests.add(request);
    cancelDrapeBtn.disabled = false;
    statusEl.textContent = "Reading local knitting, material and body sources…";
    const texts = Object.fromEntries(await Promise.all(
      Object.entries(sources).map(async ([name, file]) => [name, await readSourceText(file)]),
    ));
    if (request !== latestRequestByKind.drape || !engineReady) return;
    const resolvedPatternJson = snapshotDrapePattern ? snapshotDrapePattern.pattern_json : texts.pattern_json;
    const payload = { ...texts, pattern_json: resolvedPatternJson, arm_abduction_deg: arm, settings,
      use_priors: document.getElementById("drapePriors").value === "true",
      ...(skinning !== "lbs" ? { skinning } : {}),
      ...(handCollider !== "wrist" ? { hand_collider: handCollider } : {}),
      ...(footCollider !== "ankle" ? { foot_collider: footCollider } : {}),
      ...(patch ? { audit_patch: patch } : {}),
      ...(patchRung1 ? { audit_patch_rung1: patchRung1 } : {}) };
    if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_DRAPE_INPUT_BYTES) {
      throw new Error("The encoded drape request exceeds 32 MiB.");
    }
    const modelBytes = new Uint8Array(await model.arrayBuffer());
    if (request !== latestRequestByKind.drape || !engineReady) return;
    if (useNedo && (!nedoWeightsSummary || nedoWeightsRequest !== expectedNedoWeightsRequest)) {
      throw new Error("NeDO weights changed or were cleared while preparing the drape. Re-run drape once weights are validated.");
    }
    drapePatternByRequest.set(request, {
      pattern_json: resolvedPatternJson,
      requested_settings: settings,
      source_pattern_section: snapshotDrapePattern
        ? (snapshotDrapePattern.source_pattern_section ?? snapshotDrapePattern.source_section)
        : null,
    });
    statusEl.textContent = "Simulating the source stitch surface with the selected material…";
    worker.postMessage(
      {
        type: "drape",
        request,
        payload,
        model_bytes: modelBytes,
        ...(useNedo ? { nedo_weights_request: expectedNedoWeightsRequest } : {}),
      },
      [modelBytes.buffer],
    );
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.drape) return;
    clearDrapeResult();
    statusEl.textContent = "Drape refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingDrapeRequests.delete(request);
    syncCancelDrapeBtn();
  }
});

clearDrapePatternHandoffBtn.addEventListener("click", () => {
  const clearedSource = handedOffDrapePattern?.source_section
    ? `${handedOffDrapePattern.source_section} knit pattern`
    : "knit pattern";
  clearDrapePatternHandoff();
  invalidateSurface();
  invalidateDrape();
  clearError();
  statusEl.textContent = engineReady
    ? `Cleared ${clearedSource} handoff. Choose a local Knit Pattern JSON file to preview or drape.`
    : "Waiting for the local engine…";
});

function syncDrapeSolverControls() {
  document.getElementById("drapeRhoInf").disabled =
    document.getElementById("drapeIntegrator").value !== "generalized_alpha";
  const strat = document.getElementById("drapeNewtonStrategy").value;
  const isNedo = strat === "nedo" || strat === "nedo_fixed";
  document.getElementById("drapeNedoIterations").disabled = !isNedo;
  document.getElementById("drapeNedoWeightsFile").disabled = !isNedo;
}

document.getElementById("drapeNedoWeightsFile").addEventListener("change", async (event) => {
  const file = event?.target?.files?.[0] || document.getElementById("drapeNedoWeightsFile").files?.[0];
  clearError();
  invalidateDrape();
  const request = ++reqId;
  latestRequestByKind.nedoWeights = request;
  if (!file) {
    clearNedoWeightsState();
    if (worker) worker.postMessage({ type: "clearNedoWeights", request });
    return;
  }
  if (!Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_NEDO_WEIGHTS_BYTES) {
    clearNedoWeightsState("NeDO weights rejected");
    if (worker) worker.postMessage({ type: "clearNedoWeights", request });
    showError("Local NeDO weights file must be 1 byte to 16 MiB.");
    return;
  }
  if (!engineReady || !worker) {
    clearNedoWeightsState("Waiting for local engine…");
    showError("Wait for the local WASM engine to finish loading before choosing NeDO weights.");
    return;
  }
  try {
    clearNedoWeightsState("Validating local NeDO weights…");
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (request !== latestRequestByKind.nedoWeights || !engineReady || !worker) return;
    worker.postMessage({ type: "nedoWeights", request, bytes }, [bytes.buffer]);
  } catch (err) {
    if (request !== latestRequestByKind.nedoWeights) return;
    clearNedoWeightsState("NeDO weights rejected");
    if (worker) worker.postMessage({ type: "clearNedoWeights", request });
    showError(String(err?.message || err));
  }
});

for (const id of ["drapePattern", "drapeMaterial", "drapeMeasurements", "drapeBodyFit", "drapeModel", "drapePhotoConsent", "drapePriors",
  "drapeArm", "drapeSkinning", "drapeHands", "drapeFeet", "drapeSewSteps", "drapeGravitySteps", "drapeSettleSteps", "drapeStep",
  "drapeTolerance", "drapeSelfContact", "drapeNewtonStrategy", "drapeNedoIterations", "drapeIntegrator", "drapeRhoInf", "drapeBendingModel",
  "drapeAirDrag", "drapeRayleighMembraneS", "drapeRayleighBendingS", "drapeAdaptiveBarrier", "drapeTimeSubdivision",
  "drapePatch", "drapePatchRung1"]) {
  const changed = () => {
    if (id === "drapeMeasurements") resetPhotoConsent("drape");
    if (id === "drapePattern") {
      clearDrapePatternHandoff();
      invalidateSurface();
    }
    syncDrapeSolverControls();
    invalidateDrape();
    clearError();
    statusEl.textContent = engineReady ? "Drape inputs changed. Preview or simulate again for current results." : "Waiting for the local engine…";
  };
  document.getElementById(id).addEventListener("input", changed);
  document.getElementById(id).addEventListener("change", changed);
}
document.getElementById("surfaceView").addEventListener("input", drawSurfaceMesh);
document.getElementById("surfaceTilt").addEventListener("input", drawSurfaceMesh);
document.getElementById("surfaceBoundary").addEventListener("change", drawSurfaceMesh);
document.getElementById("drapeFrame").addEventListener("input", drawDrapeMesh);
document.getElementById("drapeView").addEventListener("input", drawDrapeMesh);

useDrapedForExportBtn.addEventListener("click", () => {
  clearError();
  if (!latestDrapedKnit) {
    showError("Simulate a knit garment in Section 5 before returning its pattern and sealed receipt for export.");
    return;
  }
  handedOffExportPattern = { ...latestDrapedKnit };
  document.getElementById("exportKind").value = "saved";
  document.getElementById("exportPattern").value = "";
  // The pattern and receipt are frozen inputs now. Keep the existing Section 5
  // source so export verification and subsequent drape edits can use that pair.
  invalidateExport({ preserveDrapeInput: true });
  selectExportMode();
  statusEl.textContent =
    `Returned ${handedOffExportPattern.pattern_name} and its original sealed drape receipt to Section 4. Check the independently selected machine, swatch qualification and material, then Verify & Build ZIP. A selected local receipt takes precedence.`;
});

useDrapedForDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestDrapedKnit) {
    showError("Simulate a knit drape in Section 5 first before sending it to Section 6.");
    return;
  }
  handedOffDyePattern = {
    ...latestDrapedKnit,
    knitout_text: null,
    knit_machine: null,
  };
  document.getElementById("dyePatternFile").value = "";
  document.getElementById("dyeDrapeReceiptFile").value = "";
  document.getElementById("dyeKnitoutFile").value = "";
  document.getElementById("dyeKnitMachine").value = "";
  document.getElementById("dyeYarnRun").value = "";
  document.getElementById("dyeMode").value = "auto";
  if (document.getElementById("dyeRegime").value === "regime3_inline_dancer") {
    document.getElementById("dyeRegime").value = "auto";
  }
  if (handedOffDyePattern.wearer_age_class) {
    document.getElementById("dyeAgeClass").value = handedOffDyePattern.wearer_age_class;
  }
  invalidateDye();
  selectDyeMode();
  updateDyePatternHandoffUi();
  statusEl.textContent =
    `Loaded draped ${handedOffDyePattern.pattern_name} and its sealed drape receipt into Section 6 Yarn Dyeing. Optimize to couple stitch map and stretch/pore bounds.`;
});

runDyeBtn.addEventListener("click", () => {
  clearError();
  invalidateDye();
  const request = latestRequestByKind.dye;
  let courses;
  let wales;
  let driftEps;
  let driftSigma;
  let wickMm;
  let transportModel;
  let expectedTransportTag;
  let preset;
  let imageFile;
  let isCircular;
  let regime;
  let machinePreset;
  let machineFile;
  let knitoutFile;
  let knitMachine;
  let patternFile;
  let drapeReceiptFile;
  let yarnRunId;
  let snapshotPattern;
  let useHandedOffKnitout = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    imageFile = document.getElementById("dyeImageFile").files[0] || null;
    patternFile = document.getElementById("dyePatternFile").files[0] || null;
    drapeReceiptFile = document.getElementById("dyeDrapeReceiptFile").files[0] || null;
    snapshotPattern = (!patternFile && handedOffDyePattern) ? { ...handedOffDyePattern } : null;
    const hasPattern = Boolean(patternFile || snapshotPattern);
    courses = hasPattern ? 10 : parseIntRange("dyeCourses", "Grid Courses", 2, 40);
    wales = hasPattern ? 10 : parseIntRange("dyeWales", "Grid Wales", 2, 40);
    const rawYarnRun = document.getElementById("dyeYarnRun").value.trim();
    if (rawYarnRun !== "") {
      if (!hasPattern) {
        throw new Error("Yarn Run ID requires choosing a Knit Pattern JSON file (or handing one off from Sections 1, 2, 4, or 5).");
      }
      if (!/^\d+$/.test(rawYarnRun)) {
        throw new Error("Yarn Run ID must be a non-negative integer.");
      }
      const parsedRun = Number(rawYarnRun);
      if (!Number.isSafeInteger(parsedRun) || parsedRun > 0xffffffff) {
        throw new Error("Yarn Run ID must fit an unsigned 32-bit integer.");
      }
      yarnRunId = parsedRun;
    } else {
      yarnRunId = null;
    }
    if (drapeReceiptFile && !hasPattern) {
      throw new Error("A Drape Receipt JSON requires choosing a Knit Pattern JSON file (or handing one off from Sections 1, 2, 4, or 5).");
    }
    driftEps = parseFiniteInput("dyeEps", "Systematic Drift ε");
    driftSigma = parseFiniteInput("dyeSigma", "Brownian σ_η");
    wickMm = parseFiniteInput("dyeWick", "Wicking σ (mm)");
    if (driftSigma < 0 || wickMm < 0) {
      throw new Error("Brownian σ_η and wicking σ (mm) cannot be negative.");
    }
    const transportChoice = document.getElementById("dyeTransportModel").value || "gaussian_capillary";
    if (transportChoice === "gaussian_capillary") {
      transportModel = { model: "gaussian_capillary" };
      expectedTransportTag = "gaussian_capillary_surrogate";
    } else if (transportChoice === "porous_yarn_pde") {
      transportModel = { model: "porous_yarn_pde", n_steps: 6, total_time_s: 1.0 };
      expectedTransportTag = "lifted_fs_transport_porous_pde";
    } else {
      throw new Error("Choose a supported Stage-1 transport model.");
    }
    preset = document.getElementById("dyePreset").value;
    const modeChoice = document.getElementById("dyeMode").value;
    if (modeChoice !== "circular" && modeChoice !== "flatbed" && modeChoice !== "auto") {
      throw new Error("Choose a supported knitting mode.");
    }
    if (modeChoice === "auto" && !hasPattern) {
      throw new Error("Auto knitting mode requires a Knit Pattern JSON; choose Circular Tube or Flatbed Boustrophedon for a synthetic grid.");
    }
    isCircular = modeChoice === "circular";
    const selectedRegime = document.getElementById("dyeRegime")?.value || "auto";
    regime = selectedRegime === "auto"
      ? (imageFile
        ? "regime1_b_circular_pooling"
        : ((preset === "horizon" || preset === "sunset")
          ? "regime1_a_stripes"
          : "regime1_b_circular_pooling"))
      : selectedRegime;
    machinePreset = document.getElementById("dyeMachine").value;
    machineFile = document.getElementById("dyeMachineFile").files[0] || null;
    knitoutFile = document.getElementById("dyeKnitoutFile").files[0] || null;
    knitMachine = document.getElementById("dyeKnitMachine").value.trim();
    useHandedOffKnitout = !knitoutFile && regime === "regime3_inline_dancer" && Boolean(snapshotPattern?.knitout_text);
    if (knitoutFile && regime !== "regime3_inline_dancer") {
      throw new Error("A Knitout v2 program is only valid with Regime 3 (Inline Dancer-Arm).");
    }
    if (regime === "regime3_inline_dancer" && !knitoutFile && !useHandedOffKnitout) {
      throw new Error("Regime 3 (Inline Dancer-Arm) requires choosing a Knitout v2 (.k) program file (or handing off a swatch from Section 1).");
    }
    if (knitMachine && !knitoutFile && !useHandedOffKnitout) {
      throw new Error("Knitting Machine Override requires choosing a Knitout v2 (.k) file (or handing off a swatch from Section 1 for Regime 3).");
    }
    if (imageFile && (!Number.isSafeInteger(imageFile.size) || imageFile.size <= 0 || imageFile.size > MAX_TARGET_IMAGE_BYTES)) {
      throw new Error("Target motif image must be a nonempty PNG, JPEG, or WebP file within the 2 MiB browser budget.");
    }
    const encoder = new TextEncoder();
    const handedOffBytes = snapshotPattern
      ? encoder.encode(snapshotPattern.pattern_json).byteLength +
        (!drapeReceiptFile && snapshotPattern.receipt_json
          ? encoder.encode(snapshotPattern.receipt_json).byteLength
          : 0) +
        (useHandedOffKnitout && snapshotPattern.knitout_text
          ? encoder.encode(snapshotPattern.knitout_text).byteLength
          : 0)
      : 0;
    const imageBase64Bytes = imageFile ? Math.ceil(imageFile.size / 3) * 4 : 0;
    const optionalFiles = [machineFile, knitoutFile, patternFile, drapeReceiptFile].filter(Boolean);
    if (optionalFiles.some((file) => !Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_EXPORT_INPUT_BYTES) ||
        optionalFiles.reduce((total, file) => total + file.size, handedOffBytes + imageBase64Bytes) > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("Target motif image, custom dye rig, Knitout, knit pattern, and drape receipt files must each be nonempty and together fit the 4 MiB budget.");
    }
  } catch (err) {
    statusEl.textContent = "Invalid input.";
    showError(String(err?.message || err));
    return;
  }
  const pixels = imageFile ? null : buildPresetPixels(preset, wales, courses);
  const basePayload = {
    machine: machinePreset,
    wearer_age_class: document.getElementById("dyeAgeClass").value,
    regime,
    ...(imageFile ? {} : { width: wales, height: courses, srgb_u8: pixels }),
    grid: [courses, wales],
    is_circular: isCircular,
    drift_eps: driftEps,
    drift_sigma_eta: driftSigma,
    wick_mm: wickMm,
    max_iters: 18,
    transport_model: transportModel,
  };
  const expectKnitPattern = Boolean(patternFile || snapshotPattern);
  const expectDrapeReceipt = Boolean(drapeReceiptFile || snapshotPattern?.receipt_json);
  const expectTargetImage = Boolean(imageFile);
  const expectRegime3Intake = regime === "regime3_inline_dancer";
  pendingDyeRequests.add(request);
  cancelDyeBtn.disabled = false;
  let dispatched = false;
  if (!imageFile && !machineFile && !knitoutFile && !patternFile && !drapeReceiptFile && !snapshotPattern) {
    targetByRequest.set(request, {
      pixels,
      w: wales,
      h: courses,
      machinePreset,
      customMachineJson: null,
      expectedTransportTag,
      expectKnitPattern: false,
      expectDrapeReceipt: false,
      expectTargetImage: false,
      expectRegime3Intake,
    });
    statusEl.textContent = "Running Kubelka–Munk + Sobol-CVaR Bertsekas L-BFGS optimizer…";
    try {
      worker.postMessage({ type: "dye", request, payload: basePayload });
      dispatched = true;
    } catch (err) {
      clearDyeResult();
      statusEl.textContent = "Dye optimization refused.";
      showError(String(err?.message || err));
    } finally {
      if (!dispatched) {
        pendingDyeRequests.delete(request);
        targetByRequest.delete(request);
      }
      cancelDyeBtn.disabled = pendingDyeRequests.size === 0;
    }
    return;
  }
  return (async () => {
    try {
      statusEl.textContent = "Reading target motif image, custom dye rig, knit pattern, and companion files…";
      const [imageBuf, customMachineJson, knitoutText, patternJson, drapeReceiptJson] = await Promise.all([
        imageFile ? imageFile.arrayBuffer() : Promise.resolve(null),
        machineFile ? readSourceText(machineFile) : Promise.resolve(null),
        knitoutFile
          ? readSourceText(knitoutFile)
          : Promise.resolve(useHandedOffKnitout ? (snapshotPattern?.knitout_text ?? null) : null),
        patternFile ? readSourceText(patternFile) : Promise.resolve(snapshotPattern?.pattern_json ?? null),
        drapeReceiptFile ? readSourceText(drapeReceiptFile) : Promise.resolve(snapshotPattern?.receipt_json ?? null),
      ]);
      if (request !== latestRequestByKind.dye || !engineReady) return;
      let targetImageBase64 = null;
      if (imageBuf !== null) {
        const imageBytes = new Uint8Array(imageBuf);
        if (imageBytes.byteLength === 0 || imageBytes.byteLength > MAX_TARGET_IMAGE_BYTES) {
          throw new Error("Target motif image must be a nonempty PNG, JPEG, or WebP file within the 2 MiB browser budget.");
        }
        targetImageBase64 = encodeBytesBase64(imageBytes);
      }
      const resolvedKnitMachine = knitMachine || (useHandedOffKnitout ? (snapshotPattern?.knit_machine || "") : "");
      const payload = {
        ...basePayload,
        ...(targetImageBase64 !== null ? { target_image_base64: targetImageBase64 } : {}),
        ...(customMachineJson !== null ? { machine_json: customMachineJson } : {}),
        ...(knitoutText !== null ? { knitout_text: knitoutText } : {}),
        ...(resolvedKnitMachine ? { knit_machine: resolvedKnitMachine } : {}),
        ...(patternJson !== null ? { pattern_json: patternJson } : {}),
        ...(yarnRunId !== null ? { yarn_run_id: yarnRunId } : {}),
        ...(drapeReceiptJson !== null ? { drape_receipt_json: drapeReceiptJson } : {}),
      };
      if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_EXPORT_INPUT_BYTES) {
        throw new Error("The encoded dye optimization request exceeds the 4 MiB budget.");
      }
      targetByRequest.set(request, {
        pixels,
        w: wales,
        h: courses,
        machinePreset,
        customMachineJson,
        expectedTransportTag,
        expectKnitPattern,
        expectDrapeReceipt,
        expectTargetImage,
        expectRegime3Intake,
      });
      statusEl.textContent = "Running Kubelka–Munk + Sobol-CVaR Bertsekas L-BFGS optimizer…";
      worker.postMessage({ type: "dye", request, payload });
      dispatched = true;
    } catch (err) {
      if (request !== latestRequestByKind.dye) return;
      clearDyeResult();
      statusEl.textContent = "Dye optimization refused.";
      showError(String(err?.message || err));
    } finally {
      if (!dispatched) {
        pendingDyeRequests.delete(request);
        targetByRequest.delete(request);
      }
      cancelDyeBtn.disabled = pendingDyeRequests.size === 0;
    }
  })();
});

clearDyePatternHandoffBtn.addEventListener("click", () => {
  const clearedSource = handedOffDyePattern?.source_section
    ? `${handedOffDyePattern.source_section} knit pattern`
    : "knit pattern";
  clearDyePatternHandoff();
  invalidateDye();
  selectDyeMode();
  clearError();
  statusEl.textContent = engineReady
    ? `Cleared ${clearedSource} handoff. Choose a local Knit Pattern JSON file or use the grid dimensions.`
    : "Waiting for the local engine…";
});

useOptimizedDyeBtn.addEventListener("click", () => {
  clearError();
  if (!latestOptimizedDye) {
    showError("Optimize a yarn dye schedule in Section 6 first before sending it to Section 7.");
    return;
  }
  handedOffDye = { ...latestOptimizedDye };
  document.getElementById("dyeExportProgram").value = "";
  document.getElementById("dyeExportReceipt").value = "";
  document.getElementById("dyeExportMachineFile").value = "";
  document.getElementById("dyeExportKind").value = "saved";
  if (!handedOffDye.machine_json && ["piezo-cmyk", "dip-3bath"].includes(handedOffDye.machine_preset)) {
    document.getElementById("dyeExportMachine").value = handedOffDye.machine_preset;
  }
  invalidateDyeExport();
  selectDyeExportMode();
  updateDyeExportHandoffUi();
  statusEl.textContent =
    `Loaded Section 6 dye program${handedOffDye.uncertainty_receipt_json ? " and uncertainty receipt" : ""} into Section 7 Verify & Export. Add Exp-4 qualification and material SHA-256 if required, then verify.`;
});

for (const id of [
  "dyeMachine",
  "dyeMachineFile",
  "dyeKnitoutFile",
  "dyeKnitMachine",
  "dyeImageFile",
  "dyePatternFile",
  "dyeYarnRun",
  "dyeDrapeReceiptFile",
  "dyeTransportModel",
  "dyeAgeClass",
  "dyePreset",
  "dyeMode",
  "dyeRegime",
  "dyeCourses",
  "dyeWales",
  "dyeEps",
  "dyeSigma",
  "dyeWick",
]) {
  const input = document.getElementById(id);
  const changed = () => {
    if (id === "dyePatternFile") {
      clearDyePatternHandoff();
      if (input.files[0]) {
        document.getElementById("dyeMode").value = "auto";
      }
    } else if (id === "dyeDrapeReceiptFile" && handedOffDyePattern) {
      handedOffDyePattern.receipt_json = null;
      updateDyePatternHandoffUi();
    } else if (id === "dyeKnitoutFile" && handedOffDyePattern?.knitout_text) {
      handedOffDyePattern.knitout_text = null;
      handedOffDyePattern.knit_machine = null;
      updateDyePatternHandoffUi();
    }
    invalidateDye();
    selectDyeMode();
    clearError();
    statusEl.textContent = engineReady
      ? "Dye optimizer inputs changed. Optimize again for current downloads."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

runDyeExportBtn.addEventListener("click", async () => {
  clearError();
  invalidateDyeExport();
  const request = latestRequestByKind.dye_export;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const kind = document.getElementById("dyeExportKind").value || "swatch";
    if (!["swatch", "saved"].includes(kind)) throw new Error("Choose a supported dye artifact mode.");
    const machine = document.getElementById("dyeExportMachine").value;
    const machineFile = document.getElementById("dyeExportMachineFile").files[0];
    const materialSha256 = document.getElementById("dyeExportMaterialSha256").value.trim();
    const created = document.getElementById("dyeExportCreated").value;
    if (materialSha256 && !/^[0-9a-fA-F]{64}$/.test(materialSha256)) {
      throw new Error("Source Material SHA-256 must contain exactly 64 hexadecimal characters.");
    }
    const useHandedOffDye = kind === "saved" && handedOffDye !== null;
    const snapshotDye = useHandedOffDye ? { ...handedOffDye } : null;
    const sources = {};
    if (machineFile) sources.machine_json = machineFile;
    let yarnId;
    if (kind === "swatch") {
      yarnId = document.getElementById("dyeExportYarn").value.trim();
      if (!yarnId) throw new Error("Yarn ID is required for the Exp-4 calibration swatch kit.");
    } else {
      if (!useHandedOffDye) {
        const programFile = document.getElementById("dyeExportProgram").files[0];
        if (!programFile) throw new Error("Choose a saved dye program JSON file (or hand one off from Section 6).");
        sources.program_json = programFile;
      }
      const qualFile = document.getElementById("dyeExportQualification").files[0];
      if (qualFile) {
        if (!materialSha256) {
          throw new Error("An Exp-4 dye qualification requires an independently entered 64-character source material SHA-256.");
        }
        sources.qualification_json = qualFile;
      } else if (materialSha256) {
        throw new Error("Source Material SHA-256 in saved dye export requires choosing an Exp-4 Dye Qualification JSON to verify against.");
      }
      const receiptFile = document.getElementById("dyeExportReceipt").files[0];
      if (receiptFile) sources.uncertainty_receipt_json = receiptFile;
    }
    const encoder = new TextEncoder();
    const handedOffBytes = snapshotDye
      ? encoder.encode(snapshotDye.program_json).byteLength +
        (!sources.uncertainty_receipt_json && snapshotDye.uncertainty_receipt_json
          ? encoder.encode(snapshotDye.uncertainty_receipt_json).byteLength
          : 0) +
        (!sources.machine_json && snapshotDye.machine_json
          ? encoder.encode(snapshotDye.machine_json).byteLength
          : 0)
      : 0;
    const files = Object.values(sources);
    if (files.some((file) => !Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_EXPORT_INPUT_BYTES) ||
        files.reduce((total, file) => total + file.size, handedOffBytes) > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("Dye source files must each be nonempty and together fit the 4 MiB budget.");
    }
    pendingDyeExportRequests.add(request);
    cancelDyeExportBtn.disabled = false;
    statusEl.textContent = kind === "swatch"
      ? "Reading custom dye rig file (if any) and building Exp-4 swatch kit…"
      : "Reading local dye program and evidence files…";
    const texts = Object.fromEntries(await Promise.all(
      Object.entries(sources).map(async ([name, file]) => [name, await readSourceText(file)]),
    ));
    if (request !== latestRequestByKind.dye_export || !engineReady) return;
    const payload = kind === "swatch"
      ? {
        machine,
        ...texts,
        yarn_id: yarnId,
        ...(materialSha256 ? { material_sha256: materialSha256 } : {}),
        ...(created ? { created } : {}),
      }
      : {
        machine,
        ...(snapshotDye?.machine_json ? { machine_json: snapshotDye.machine_json } : {}),
        ...(snapshotDye ? { program_json: snapshotDye.program_json } : {}),
        ...(snapshotDye?.uncertainty_receipt_json ? { uncertainty_receipt_json: snapshotDye.uncertainty_receipt_json } : {}),
        ...texts,
        ...(materialSha256 ? { material_sha256: materialSha256 } : {}),
        ...(created ? { created } : {}),
      };
    if (encoder.encode(JSON.stringify(payload)).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The encoded dye export request exceeds the 4 MiB budget.");
    }
    statusEl.textContent = kind === "swatch"
      ? "Generating verified Exp-4 bleed calibration swatch ZIP…"
      : "Verifying saved dye program hazards, read-back, and building ZIP…";
    worker.postMessage({
      type: kind === "swatch" ? "dye_swatch" : "dye_export",
      request,
      payload,
    });
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.dye_export) return;
    clearDyeExportResult();
    statusEl.textContent = "Dye export refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingDyeExportRequests.delete(request);
    cancelDyeExportBtn.disabled = pendingDyeExportRequests.size === 0;
  }
});

clearDyeExportHandoffBtn.addEventListener("click", () => {
  clearDyeExportHandoff();
  invalidateDyeExport();
  selectDyeExportMode();
  clearError();
  statusEl.textContent = engineReady
    ? "Cleared Section 6 dye program handoff. Choose a local Saved Dye Program JSON file or optimize again."
    : "Waiting for the local engine…";
});

for (const id of [
  "dyeExportKind",
  "dyeExportMachine",
  "dyeExportMachineFile",
  "dyeExportYarn",
  "dyeExportProgram",
  "dyeExportQualification",
  "dyeExportReceipt",
  "dyeExportMaterialSha256",
  "dyeExportCreated",
]) {
  const input = document.getElementById(id);
  const changed = () => {
    if (id === "dyeExportProgram") {
      clearDyeExportHandoff();
    } else if (id === "dyeExportReceipt" && handedOffDye) {
      handedOffDye.uncertainty_receipt_json = null;
      updateDyeExportHandoffUi();
    } else if (id === "dyeExportMachineFile" && handedOffDye) {
      handedOffDye.machine_json = null;
      updateDyeExportHandoffUi();
    }
    invalidateDyeExport();
    selectDyeExportMode();
    clearError();
    statusEl.textContent = engineReady
      ? "Dye export inputs changed. Verify again to build current downloads."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

runShellBtn.addEventListener("click", async () => {
  clearError();
  invalidateShell();
  const request = latestRequestByKind.shell;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const kind = document.getElementById("shellKind").value || "anny";
    if (!["anny", "explicit"].includes(kind)) throw new Error("Choose a supported anatomy source mode.");
    if (kind === "explicit") {
      const sourceFile = document.getElementById("shellSourceFile").files[0];
      if (!sourceFile) throw new Error("Choose an explicit anatomical source JSON file.");
      if (!Number.isSafeInteger(sourceFile.size) || sourceFile.size <= 0 || sourceFile.size > MAX_SHELL_INPUT_BYTES) {
        throw new Error("Explicit anatomical source JSON must be a nonempty file no larger than 16 MiB.");
      }
      pendingShellRequests.add(request);
      cancelShellBtn.disabled = false;
      statusEl.textContent = "Reading explicit anatomical source JSON…";
      const sourceJson = await readSourceText(sourceFile);
      if (request !== latestRequestByKind.shell || !engineReady) return;
      if (new TextEncoder().encode(sourceJson).byteLength > MAX_SHELL_INPUT_BYTES) {
        throw new Error("Explicit anatomical source JSON exceeds the 16 MiB budget.");
      }
      statusEl.textContent = "Extracting 3D anatomical ease shell from explicit source geometry…";
      worker.postMessage({ type: "shell_explicit", request, source_json: sourceJson });
      dispatched = true;
    } else {
      const { fit: bodyFitFile, model: modelFile } = bodySources("shell");
      if (!bodyFitFile) throw new Error("Choose an accepted body report JSON file.");
      if (!Number.isSafeInteger(bodyFitFile.size) || bodyFitFile.size <= 0 || bodyFitFile.size > MAX_SHELL_INPUT_BYTES) {
        throw new Error("Accepted body report JSON must be a nonempty file no larger than 16 MiB.");
      }
      if (!modelFile) throw new Error("Choose the matching Anny body model file.");
      if (!Number.isSafeInteger(modelFile.size) || modelFile.size <= 0 || modelFile.size > MAX_ANNY_MODEL_BYTES) {
        throw new Error("The Anny body model must be a nonempty file no larger than 512 MiB.");
      }
      const region = document.getElementById("shellRegion").value;
      if (!["left_sleeve", "right_sleeve", "torso", "full_upper_body", "full_lower_body"].includes(region)) {
        throw new Error("Choose a supported Anny target region.");
      }
      const pose = document.getElementById("shellPose").value;
      if (!["drape", "rest", "arms-up", "seated", "squat"].includes(pose)) {
        throw new Error("Choose a supported anatomical body pose.");
      }
      const skinning = document.getElementById("shellSkinning").value;
      if (!["lbs", "dqs"].includes(skinning)) {
        throw new Error("Choose a supported skinning mode (lbs or dqs).");
      }
      const torsoEase = parseFiniteInput("shellTorsoEase", "Torso Radial Ease (mm)");
      const limbEase = parseFiniteInput("shellLimbEase", "Limb Radial Ease (mm)");
      const minClearance = parseFiniteInput("shellMinClearance", "Min Clearance Bound (mm)");
      if (minClearance < 0) {
        throw new Error("Min Clearance Bound (mm) cannot be negative.");
      }
      const allowNegativeEase = Boolean(document.getElementById("shellAllowNegativeEase").checked);
      if ((torsoEase < 0 || limbEase < 0) && !allowNegativeEase) {
        throw new Error("Negative wearing ease requires checking Allow negative wearing ease.");
      }
      const payload = {
        region,
        ease: {
          torso_radial_mm: torsoEase,
          limb_radial_mm: limbEase,
          min_clearance_mm: minClearance,
          allow_negative_ease: allowNegativeEase,
        },
        pose,
        skinning,
      };
      if (new TextEncoder().encode(JSON.stringify(payload)).byteLength > MAX_SHELL_INPUT_BYTES) {
        throw new Error("The anatomical shell request exceeds the 16 MiB budget.");
      }
      pendingShellRequests.add(request);
      cancelShellBtn.disabled = false;
      statusEl.textContent = "Reading accepted body report and matching Anny model…";
      const acceptedReportJson = await readSourceText(bodyFitFile);
      if (request !== latestRequestByKind.shell || !engineReady) return;
      if (new TextEncoder().encode(acceptedReportJson).byteLength > MAX_SHELL_INPUT_BYTES) {
        throw new Error("Accepted body report JSON exceeds the 16 MiB budget.");
      }
      const modelBytes = new Uint8Array(await modelFile.arrayBuffer());
      if (request !== latestRequestByKind.shell || !engineReady) return;
      statusEl.textContent = `Extracting 3D anatomical ${region} ease shell from accepted Anny body…`;
      worker.postMessage(
        {
          type: "shell_anny",
          request,
          accepted_report_json: acceptedReportJson,
          payload,
          model_bytes: modelBytes,
        },
        [modelBytes.buffer],
      );
      dispatched = true;
    }
  } catch (err) {
    if (request !== latestRequestByKind.shell) return;
    clearShellResult();
    statusEl.textContent = "Anatomical shell refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingShellRequests.delete(request);
    cancelShellBtn.disabled = pendingShellRequests.size === 0;
  }
});

useExtractedShellBtn.addEventListener("click", () => {
  clearError();
  if (!latestExtractedShell) {
    showError("Extract a 3D anatomical ease shell first before sending it to Section 4 shaping.");
    return;
  }
  handedOffShell = { ...latestExtractedShell };
  const exportShellInput = document.getElementById("exportShell");
  exportShellInput.value = "";
  document.getElementById("exportKind").value = "shape";
  invalidateExport();
  selectExportMode();
  updateShellHandoffUi();
  statusEl.textContent =
    `Loaded extracted shell.json (SHA-256 ${handedOffShell.shell_sha256.slice(0, 12)}…) into Section 4 shaping. Choose wearer, yarn and gauge, then verify to build the garment ZIP.`;
});

for (const id of [
  "shellKind",
  "shellBodyFit",
  "shellModel",
  "shellPhotoConsent",
  "shellRegion",
  "shellPose",
  "shellSkinning",
  "shellTorsoEase",
  "shellLimbEase",
  "shellMinClearance",
  "shellAllowNegativeEase",
  "shellSourceFile",
]) {
  const input = document.getElementById(id);
  const changed = () => {
    invalidateShell();
    selectShellMode();
    clearError();
    statusEl.textContent = engineReady
      ? "Anatomical shell inputs changed. Extract again for current downloads."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

runInspectBtn.addEventListener("click", async () => {
  clearError();
  invalidateInspect();
  const request = latestRequestByKind.inspect;
  let dispatched = false;
  try {
    if (!engineReady) throw new Error("Wait for the local engine to finish loading.");
    const pattern = document.getElementById("inspectPattern").files[0] || null;
    const snapshotPattern = (!pattern && handedOffInspectPattern) ? { ...handedOffInspectPattern } : null;
    if (!pattern && !snapshotPattern) {
      throw new Error("Choose a saved knitting pattern JSON file (or hand one off from Section 2, 2b, or 4).");
    }
    const actualGauge = document.getElementById("inspectGauge").files[0];
    const qualification = document.getElementById("inspectQualification").files[0];
    const sources = {
      ...(pattern ? { pattern_json: pattern } : {}),
      ...(actualGauge ? { actual_gauge_json: actualGauge } : {}),
      ...(qualification ? { qualification_json: qualification } : {}),
    };
    const encoder = new TextEncoder();
    const handedOffBytes = snapshotPattern
      ? encoder.encode(String(snapshotPattern.pattern_json || "")).byteLength
      : 0;
    if (snapshotPattern && (typeof snapshotPattern.pattern_json !== "string" || handedOffBytes <= 0)) {
      throw new Error("The handed-off knitting pattern JSON must be nonempty.");
    }
    const files = Object.values(sources);
    if (files.some((file) => !Number.isSafeInteger(file.size) || file.size <= 0) ||
        files.reduce((total, file) => total + file.size, handedOffBytes) > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("Pattern, actual gauge, and qualification files must be nonempty and fit the combined 4 MiB budget.");
    }
    // Freeze all controls before asynchronous reads; source and evidence stay as original text.
    const options = {};
    for (const [id, key, label] of [
      ["inspectSkeinLength", "skein_length_m", "Length per Skein (m)"],
      ["inspectSkeinWeight", "skein_weight_g", "Mass per Skein (g)"],
      ["inspectWaste", "waste_factor_pct", "Extra Yarn Allowance (%)"],
    ]) {
      if (!document.getElementById(id).value.trim()) continue;
      const value = parseFiniteInput(id, label);
      if (key === "waste_factor_pct" ? value < 0 || value > 100 : value <= 0) {
        throw new Error(`${label} must be ${key === "waste_factor_pct" ? "between 0 and 100" : "strictly positive"}.`);
      }
      options[key] = value;
    }
    const materialSha256 = document.getElementById("inspectMaterialSha256").value.trim();
    if (materialSha256) {
      if (!/^[0-9a-fA-F]{64}$/.test(materialSha256)) {
        throw new Error("Source Material SHA-256 must contain exactly 64 hexadecimal characters.");
      }
      options.material_sha256 = materialSha256;
    }
    const rawMachines = document.getElementById("inspectMachines").value.trim();
    if (rawMachines) {
      const machines = rawMachines.split(",").map((id) => id.trim());
      if (machines.some((id) => !id) || machines.length > 16) {
        throw new Error("Enter at most 16 comma-separated machine profile IDs, without empty entries.");
      }
      options.machines = machines;
    }
    pendingInspectRequests.add(request);
    cancelInspectBtn.disabled = false;
    statusEl.textContent = "Reading the local pattern, actual gauge, and qualification…";
    const texts = Object.fromEntries(await Promise.all(
      Object.entries(sources).map(async ([name, file]) => [name, await readSourceText(file)]),
    ));
    if (request !== latestRequestByKind.inspect || !engineReady) return;
    if (actualGauge) {
      try {
        options.actual_gauge = JSON.parse(texts.actual_gauge_json);
      } catch {
        throw new Error("Actual Gauge must contain valid JSON.");
      }
      if (!options.actual_gauge || typeof options.actual_gauge !== "object" || Array.isArray(options.actual_gauge)) {
        throw new Error("Actual Gauge must be a GaugeSpec JSON object.");
      }
    }
    const payload = {
      pattern_json: pattern ? texts.pattern_json : snapshotPattern.pattern_json,
      options,
      ...(qualification ? { qualification_json: texts.qualification_json } : {}),
    };
    if (encoder.encode(JSON.stringify(payload)).byteLength > MAX_EXPORT_INPUT_BYTES) {
      throw new Error("The encoded pattern inspection request exceeds the 4 MiB budget.");
    }
    statusEl.textContent = "Inspecting the pattern and compiling each selected machine profile…";
    worker.postMessage({ type: "inspect", request, payload });
    dispatched = true;
  } catch (err) {
    if (request !== latestRequestByKind.inspect) return;
    clearInspectResult();
    statusEl.textContent = "Pattern inspection refused.";
    showError(String(err?.message || err));
  } finally {
    if (!dispatched) pendingInspectRequests.delete(request);
    cancelInspectBtn.disabled = pendingInspectRequests.size === 0;
  }
});

clearInspectPatternHandoffBtn.addEventListener("click", () => {
  clearError();
  clearInspectPatternHandoff();
  invalidateInspect();
  statusEl.textContent = "Cleared handed-off pattern in Section 9 Inspect.";
});

for (const id of ["inspectPattern", "inspectGauge", "inspectQualification", "inspectMaterialSha256", "inspectMachines", "inspectSkeinLength", "inspectSkeinWeight", "inspectWaste"]) {
  const input = document.getElementById(id);
  const changed = () => {
    if (id === "inspectPattern") clearInspectPatternHandoff();
    invalidateInspect();
    clearError();
    statusEl.textContent = engineReady
      ? "Inspection inputs changed. Inspect again for a current report."
      : "Waiting for the local engine…";
  };
  input.addEventListener("input", changed);
  input.addEventListener("change", changed);
}

if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
  if (window.location?.search) receivePhotoBody();
  window.addEventListener("pagehide", () => {
    invalidateSwatch();
    invalidateSwatchRecord();
    invalidatePanel();
    invalidateOutline();
    invalidatePullover();
    clearDownloads(document.getElementById("bodyDesignDownloads"));
    invalidateExport();
    invalidateSurface();
    invalidateDrape();
    invalidateDye();
    invalidateDyeExport();
    invalidateShell();
    invalidateInspect();
  });
}

applyOutlinePreset();
applyShapeMachineDefaults();
resetSwatchRecordSource();
selectExportMode();
selectDyeMode();
selectDyeExportMode();
selectShellMode();
syncDrapeSolverControls();
applyDraftGaugePrior("panel");
applyDraftGaugePrior("pullover");
syncDraftGaugeControls("panel");
syncDraftGaugeControls("pullover");
updateExportPatternHandoffUi();
updateShellHandoffUi();
updateDrapePatternHandoffUi();
updateDyePatternHandoffUi();
updateDyeExportHandoffUi();
updateInspectPatternHandoffUi();
startWorker();
