const $ = id => document.getElementById(id);
let worker = null, ticket = 0, busy = false, scale = null, bitmap = null, pending = [];
let examplePhoto = null;
const activePhoto = () => $("photo").files[0] ?? examplePhoto;
// The bundled JPEG and its oriented-photo.png remain practice material when reopened under any name.
const sleeveImages=new Set([
  "7a32ec8d4f3798f67e4943639e2c3026cfca8311c46b2b27a1790c2b58ac4fd7",
  "0ce23d58db76f0213bce0c9af19a8597126c8a30577d60f0df6798c7eae92873"
]);
const isSleeve=(file,source)=>file===examplePhoto || sleeveImages.has(source?.image_input?.sha256);
let sourceUrls = [], resultUrls = [], draftUrls = [];
let ruler = null;
let candidate = null;
const rulerUrls = [];
let pointSource = null;
let importedOptions = null;
let photoRecords = null, workbenchTransfer = null;
let sectionWorker = null, sectionTicket = 0, sectionBusy = false, sectionRecords = null;
const sectionSources = {width:null,depth:null}, sectionUrls = [];
const materialsOrigin = new URL(import.meta.url).origin;
let materialsToken = new URL(window.location.href).searchParams.get("materialsReturn");
let materialsTarget = materialsToken && /^[0-9a-f]{32}$/.test(materialsToken) && materialsOrigin !== "null" ? window.opener : null;
const stripReturn = !!materialsTarget && new URL(window.location.href).searchParams.get("strip") === "1";
$("returnMaterials").hidden = !materialsTarget;
$("sectionMaterials").hidden = !materialsTarget || stripReturn;
if (stripReturn) {
  $("returnMaterials").textContent = "Return to strip recorder";
  $("openWorkbench").hidden = true;
  $("name").value = "";
  $("name").placeholder = "S0_FIT_2N_gauge";
  $("evidenceInstructions").textContent = "Check the strip ID, load, gauge and optional width. Save the report with your original image. " +
    "Returning the distances for review leaves the station unchanged until you confirm the estimate in the recorder.";
}
let cameraWorker = null, cameraTicket = 0, cameraBusy = false, cameraResult = null, generatedCalibration = null;
const cameraUrls = [];
let cameraViewInputs = [];
let triangulationWorker = null, triangulationTicket = 0, triangulationBusy = false;
const triangulationUrls = [];
let bodyFitWorker = null, bodyFitTicket = 0, bodyFitBusy = false;
let bodyFitSources = null, bodyFitTransfer = null;
const bodyFitUrls = [];
let bodyPreparedSource = null;
let bodyCaptureWorker = null, bodyCaptureTicket = 0, bodyCaptureBusy = false;
let bodyCaptureCatalogue = null, bodyCaptureModelFile = null, bodyCaptureGenerated = null, bodyCaptureRowId = 0;
let bodyCaptureRows = {shapes:[],roots:[],joints:[],measurements:[]}, bodyCaptureInputs = [];
let bodyCaptureLensRows = [];
const bodyCaptureUrls = [];
const bodyCapturePendingImages = new Map();
let bodyTargetsWorker = null, bodyTargetsTicket = 0, bodyTargetsBusy = false;
let bodyTargetsView = null, bodyTargetsSource = null, bodyTargetsToken = null;
const bodyTargetsUrls = [];
let bodyStartsWorker = null, bodyStartsTicket = 0, bodyStartsBusy = false;
let bodyStartsSource = null, bodyStartsView = null, bodyStartsDraft = [], bodyStartsFixedDraft = [], bodyStartsSelected = 0, bodyStartsPending = false;
const bodyStartsUrls = [];
let bodyStartsInputs = [], bodyStartsFixedInputs = [];
let bodyPointsWorker = null, bodyPointsTicket = 0, bodyPointsBusy = false, bodyPointsPending = false;
let bodyPointsSource = null, bodyPointsView = null, bodyPointsDraft = [], bodyPointsSelected = 0;
let bodyPointsReviewText = null;
let bodyPointsImageWorker = null, bodyPointsImageTicket = 0, bodyPointsImageBusy = false, bodyPointsBitmap = null;
let bodySilhouetteDrawing = null;
const bodyPointsUrls = [];
let bodyReviewWorker = null, bodyReviewTicket = 0, bodyReviewBusy = false, bodyReviewValue = null, bodyReviewText = null;
let bodyReviewImageWorker = null, bodyReviewImageTicket = 0, bodyReviewImageBusy = false, bodyReviewBitmap = null;
const bodyReviewUrls = [];
const status = text => {$("status").textContent=text;};
function pointText() {
  const displayed=$("points").value;
  return pointSource?.displayed===displayed?pointSource.text:displayed;
}
function pointPairs(text=pointText()) {
  const pairs=JSON.parse(text);
  if(!pairs || typeof pairs!=="object" || Array.isArray(pairs)) throw Error("Points must be a JSON object of named pairs.");
  return pairs;
}
function checkedPointPairs(text) {
  if(typeof text!=="string" || new Blob([text]).size>256*1024) throw Error("Point JSON must be at most 256 KiB.");
  const pairs=pointPairs(text);
  for(const spec of Object.values(pairs)) {
    const pair=Array.isArray(spec)?spec:spec?.points;
    if(!Array.isArray(pair) || pair.length!==2 || pair.some(p=>!Array.isArray(p) || p.length!==2 || !p.every(Number.isFinite))) {
      throw Error("Point file must contain named pairs of finite [x, y] coordinates.");
    }
  }
  return pairs;
}
function checkedOptions(text) {
  if(typeof text!=="string" || new Blob([text]).size>256*1024) throw Error("Options JSON must be at most 256 KiB.");
  const value=JSON.parse(text), keys=["depth_offset_mm","camera_distance_mm","click_px","sheet_level_sigma_deg","bootstrap","seed"];
  if(!value || typeof value!=="object" || Array.isArray(value) ||
      Object.entries(value).some(([key,entry])=>!keys.includes(key) || typeof entry!=="number" || !Number.isFinite(entry))) {
    throw Error("Choose a photo-options.json object containing only finite measurement settings.");
  }
}
function controls() {
  const captureLocked=bodyCaptureBusy || bodyCaptureOtherBusy();
  const captureModel=bodyCaptureCatalogue && bodyCaptureModelFile===$("bodyFitModel").files[0];
  $("bodyCaptureCatalogue").disabled=captureLocked || !$("bodyFitModel").files.length;
  $("bodyCaptureEditor").hidden=!captureModel;
  $("bodyCaptureRun").disabled=captureLocked || !captureModel || $("bodyCaptureImages").files.length<2 ||
    $("bodyCaptureImages").files.length>8 || !$("bodyCaptureCalibration").files.length || !$("bodyCaptureSheet").files.length;
  $("bodyCaptureCancel").disabled=!bodyCaptureBusy;
  $("bodyCaptureClear").disabled=bodyCaptureBusy || !bodyCaptureGenerated;
  for(const input of bodyCaptureInputs) input.disabled=captureLocked;
  for(const row of bodyCaptureLensRows) {
    row.enabled.disabled=captureLocked;
    for(const input of [row.calibration,row.lens,row.rotation]) input.disabled=captureLocked || !row.enabled.checked;
  }
  for(const row of [...bodyCaptureRows.shapes,...bodyCaptureRows.roots,...bodyCaptureRows.joints]) {
    row.value.disabled ||= row.mode.value!=="fixed";
    row.lower.disabled ||= row.mode.value!=="fit"; row.upper.disabled ||= row.mode.value!=="fit";
  }
  for(const id of ["bodyCaptureShapeName","bodyCaptureJointName","bodyCaptureMeasurementName","bodyCaptureAge","bodyCaptureGender","bodyCaptureScale","bodyCaptureEvidence"]) $(id).disabled=captureLocked || !captureModel;
  $("bodyCaptureShapeAdd").disabled=captureLocked || !captureModel || !$("bodyCaptureShapeName").value;
  $("bodyCaptureJointAdd").disabled=captureLocked || !captureModel || !$("bodyCaptureJointName").value || bodyCaptureRows.joints.length>=32;
  $("bodyCaptureMeasurementAdd").disabled=captureLocked || !captureModel || !$("bodyCaptureMeasurementName").value || bodyCaptureRows.measurements.length>=32;
  const targetsBlocked=bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView!==null;
  $("bodyTargetsLoad").disabled=targetsBlocked || bodyFitBusy || bodyStartsBusy || bodyStartsPending || bodyPointsBusy || bodyPointsPending ||
    !$("bodyFitModel").files.length || !bodyInputFile();
  $("bodyTargetsCancel").disabled=!targetsBlocked;
  $("bodyTargetsFrame").hidden=!bodyTargetsView || bodyTargetsBusy;
  const startsBlocked=bodyStartsBusy || bodyStartsPending || targetsBlocked;
  const pointsBlocked=bodyPointsBusy || bodyPointsPending, startCount=bodyPreparedSource?.start_count;
  $("bodyFitRun").disabled=bodyFitBusy || startsBlocked || pointsBlocked || startCount<2 || !$("bodyFitModel").files.length || !bodyInputFile();
  $("bodyFitOpen").disabled=bodyFitBusy || startsBlocked || pointsBlocked || !$("bodyFitModel").files.length || !$("bodyFitSaved").files.length;
  $("bodyFitCancel").disabled=!bodyFitBusy;
  $("bodyFitWorkbench").disabled=bodyCaptureBusy || bodyFitBusy || !bodyFitSources;
  $("bodyFitKnit").disabled=$("bodyFitWorkbench").disabled;
  $("bodyFitReviewRun").disabled=bodyCaptureBusy || bodyReviewBusy || bodyFitBusy || !bodyFitSources;
  $("bodyFitReviewCancel").disabled=!bodyReviewBusy && !bodyReviewImageBusy;
  $("bodyFitReviewFrame").disabled=bodyFitBusy || !bodyFitSources;
  $("bodyFitStartRun").disabled=bodyReviewBusy || bodyFitBusy || startsBlocked || pointsBlocked || startCount===0 || !$("bodyFitModel").files.length || !bodyInputFile();
  $("bodyFitStartIndex").disabled=bodyFitBusy; $("bodyFitStartFrame").disabled=bodyFitBusy;
  $("bodyFitAcceptedReviewControls").hidden=!bodyFitSources;
  const reviewImageUnavailable=bodyCaptureBusy || bodyFitBusy || bodyReviewBusy || !bodyReviewValue?.source_image;
  $("bodyFitReviewImage").disabled=reviewImageUnavailable;
  $("bodyFitReviewImageRun").disabled=reviewImageUnavailable || bodyReviewImageBusy ||
    !($("bodyFitReviewImage").files.length || capturedBodyImage(bodyReviewValue?.source_image?.image_name));
  $("bodyFitReviewImageClear").disabled=!bodyReviewImageBusy && !bodyReviewBitmap && !$("bodyFitReviewImage").files.length;
  $("bodyStartsLoad").disabled=startsBlocked || pointsBlocked || bodyFitBusy || bodyStartsView!==null || !$("bodyFitModel").files.length || !bodyInputFile();
  $("bodyStartsEditor").hidden=bodyStartsView===null;
  const startsLocked=bodyStartsBusy || bodyFitBusy || pointsBlocked, hasStart=!!bodyStartsDraft[bodyStartsSelected];
  const hasPoseParams=Boolean(bodyStartsView?.pose?.length), fixedChanged=bodyStartsFixedChanged();
  const fixedCheck=hasPoseParams?bodyStartsFixedMismatches():{mismatches:0,invalidFixedCount:0,fixedCount:0};
  $("bodyStartsFixedSection").hidden=!hasPoseParams;
  $("bodyStartsSelect").disabled=startsLocked || !bodyStartsDraft.length;
  for(const id of ["bodyStartsCopy","bodyStartsRemove","bodyStartsMidpoint"]) $(id).disabled=startsLocked || !hasStart;
  $("bodyStartsCopy").disabled ||= bodyStartsDraft.length>=4;
  $("bodyStartsAdd").disabled=startsLocked || !bodyStartsView || bodyStartsDraft.length>=4;
  $("bodyStartsApply").disabled=startsLocked || !bodyStartsPending || (!bodyStartsDraft.length && !fixedChanged);
  $("bodyStartsCancel").disabled=!bodyStartsPending && !bodyStartsBusy;
  $("bodyStartsReset").disabled=!bodyStartsView && !bodyStartsBusy;
  $("bodyStartsReconcile").disabled=startsLocked || !hasPoseParams || !bodyStartsDraft.length || fixedCheck.mismatches===0 || fixedCheck.invalidFixedCount>0;
  if(hasPoseParams) {
    $("bodyStartsReconcileStatus").textContent=fixedCheck.invalidFixedCount>0
      ? "Enter finite fixed pose values strictly inside declared bounds before reconciling starts."
      : fixedCheck.mismatches>0
        ? `${fixedCheck.mismatches} start pose coordinate(s) disagree with prescribed fixed pose values. Reconcile all starts explicitly before applying.`
        : fixedCheck.fixedCount>0
          ? (bodyStartsDraft.length ? "All starts agree with the prescribed fixed pose values." : "Fixed pose constraints prescribed; add complete starts or apply constraints now.")
          : "No per-frame fixed pose constraints prescribed; all declared pose controls are free.";
  }
  for(const input of bodyStartsInputs) input.disabled=startsLocked || input.readOnly;
  for(const entry of bodyStartsFixedInputs) entry.control.disabled=startsLocked || entry.whenDisabled();
  const pointsLocked=bodyPointsBusy || bodyFitBusy || startsBlocked, pointName=$("bodyPointsTarget").value;
  const pointFrame=bodyPointsView?.frames[bodyPointsSelected], originalPoint=pointFrame?.keypoints.find(p=>p.name===pointName);
  $("bodyPointsLoad").disabled=pointsBlocked || bodyFitBusy || startsBlocked || !!bodyPointsView || !$("bodyFitModel").files.length || !bodyInputFile();
  $("bodyPointsEditor").hidden=!bodyPointsView;
  for(const id of ["bodyPointsFrame","bodyPointsTarget"]) $(id).disabled=pointsLocked;
  for(const id of ["bodyPointsX","bodyPointsY"]) $(id).disabled=pointsLocked || !pointName;
  for(const id of ["bodyPointsSigma","bodyPointsPartition"]) $(id).disabled=pointsLocked || !pointName || !!originalPoint;
  $("bodyPointsRemove").disabled=pointsLocked || !bodyPointsDraft[bodyPointsSelected]?.keypoints.some(p=>p.name===pointName);
  $("bodyPointsApply").disabled=pointsLocked || !bodyPointsPending;
  $("bodyPointsCancel").disabled=!bodyPointsBusy && !bodyPointsPending;
  $("bodyPointsReset").disabled=!bodyPointsView && !bodyPointsBusy;
  $("bodyPointsImage").disabled=pointsLocked || !pointFrame?.image_review;
  $("bodyPointsImageRun").disabled=pointsLocked || bodyPointsImageBusy || !pointFrame?.image_review ||
    !($("bodyPointsImage").files.length || capturedBodyImage(pointFrame?.image_name));
  $("bodyPointsImageClear").disabled=!bodyPointsImageBusy && !bodyPointsBitmap && !$("bodyPointsImage").files.length;
  const silhouette=bodyPointsDraft[bodyPointsSelected]?.silhouette, slice=silhouette?.lines[Number($("bodySilhouetteLine").value)];
  const silhouetteLocked=pointsLocked || pointFrame?.silhouette_editable!==true;
  const originalSlice=originalBodySilhouetteSlice(slice,pointFrame);
  $("bodySilhouetteLine").disabled=pointsLocked || !silhouette?.lines.length;
  $("bodySilhouetteAdd").disabled=silhouetteLocked || (silhouette?.lines.length ?? 0)>=64;
  $("bodySilhouetteRemove").disabled=silhouetteLocked || !slice;
  $("bodySilhouetteClear").disabled=silhouetteLocked || !silhouette;
  for(const id of ["bodySilhouetteAxis","bodySilhouetteAt","bodySilhouetteSigma","bodySilhouettePartition"]) $(id).disabled=silhouetteLocked || !slice || !!originalSlice;
  $("bodySilhouetteIntervals").disabled=silhouetteLocked || !slice || slice.background;
  $("bodySilhouetteBackground").disabled=silhouetteLocked || !slice;
  $("bodySilhouetteEvidence").disabled=silhouetteLocked || !silhouette;
  $("bodySilhouettePick").disabled=silhouetteLocked || !slice || slice.background || !bodyPointsBitmap;
  $("bodySilhouettePickCancel").disabled=!bodySilhouetteDrawing;
  const maskLocked=pointsLocked || bodyPointsPending || !pointFrame || !!pointFrame.silhouette;
  for(const id of ["bodyMaskFile","bodyMaskFitRows","bodyMaskCheckRows","bodyMaskFitColumns","bodyMaskCheckColumns","bodyMaskSigma","bodyMaskEvidence"]) $(id).disabled=maskLocked;
  $("bodyMaskImport").disabled=maskLocked || !$("bodyMaskFile").files.length;
  const operation=$("geometryOperation").value, bundle=operation==="bundle-adjust", still=operation==="still-window", triangulate=operation==="triangulate", distance=operation==="triangulate-distance";
  $("geometryNoiseControls").hidden=!triangulate; $("geometryBundleControls").hidden=!bundle;
  $("geometryDistanceHelp").hidden=!distance;
  $("geometryStillControls").hidden=!still;
  $("triangulationNoise").disabled=!triangulate; $("triangulationLensNoise").disabled=!triangulate;
  $("triangulationSheetNoise").disabled=!triangulate; $("triangulationReferenceScaleNoise").disabled=!triangulate; $("bundleIterations").disabled=!bundle;
  $("geometryInputKind").textContent=still?"ftx-still-window-input/1":bundle?"ftx-bundle-input/1":distance?"ftx-triangulation-distance-input/1":"ftx-triangulation-input/1";
  $("triangulationRun").textContent=still?"Assess still-window candidate":bundle?"Refine cameras and landmarks":distance?"Measure straight distance":"Triangulate landmark";
  $("triangulationRun").disabled=triangulationBusy || !$("triangulationInput").files.length;
  $("triangulationCancel").disabled=!triangulationBusy;
  $("triangulationClearNoise").disabled=!triangulate || !$("triangulationNoise").files.length;
  $("triangulationClearLensNoise").disabled=!triangulate || !$("triangulationLensNoise").files.length;
  $("triangulationClearSheetNoise").disabled=!triangulate || !$("triangulationSheetNoise").files.length;
  $("triangulationClearReferenceScaleNoise").disabled=!triangulate || !$("triangulationReferenceScaleNoise").files.length;
  const charuco=$("referenceMode").value==="charuco", calibrated=charuco && ($("calibration").files.length>0 || generatedCalibration!==null);
  $("plainControls").hidden=charuco; $("charucoControls").hidden=!charuco; $("lensControls").hidden=!calibrated;
  $("paper").disabled=charuco; $("sheet").disabled=!charuco; $("calibration").disabled=!charuco;
  $("clearCalibration").disabled=!calibrated;
  $("analyze").disabled=busy || cameraBusy || sectionBusy || !activePhoto() || (charuco && !$("sheet").files.length);
  const canMeasure=!busy && !cameraBusy && !sectionBusy && scale?.ok===true && !pending.length && !candidate;
  $("rulerFields").hidden=!$("rulerRequired").checked;
  $("rulerSecondFields").hidden=!$("rulerSecond").checked;
  $("rulerStart").disabled=!canMeasure || !!ruler;
  $("rulerReset").disabled=!ruler;
  $("rulerCancelMark").disabled=!pickingRuler() || ruler.clicks.length%2===0 || !!candidate;
  for(const id of ["rulerInstrument","rulerLength","rulerLimit","rulerRepeats","rulerSecond",
    "rulerInstrumentB","rulerLengthB","rulerLimitB"]) $(id).disabled=!!ruler;
  $("measure").disabled=!canMeasure || (!!$("rulerRequired").checked && !ruler?.passed);
  $("openWorkbench").disabled=busy || cameraBusy || sectionBusy || photoRecords===null;
  $("returnMaterials").disabled=busy || cameraBusy || sectionBusy || photoRecords===null || !materialsTarget;
  $("pointFile").disabled=!bitmap || scale?.ok!==true;
  $("draftFile").disabled=cameraBusy || !bitmap || scale?.ok!==true;
  $("saveDraft").disabled=busy || cameraBusy || !bitmap || scale?.ok!==true || pending.length>0 || !!candidate;
  $("optionsFile").disabled=cameraBusy;
  $("useFormOptions").disabled=importedOptions===null;
  for(const id of ["distance","depth","click","level","bootstrap"]) $(id).disabled=importedOptions!==null;
  $("optionsSource").textContent=importedOptions ?? "";
  $("optionsSource").hidden=importedOptions===null;
  $("optionsSummary").textContent=importedOptions===null?"Using the form values below (bootstrap seed 0).":
    "Using imported settings below; form values are inactive. Rust checks these settings when measuring.";
  let namedPair=false;
  try {namedPair=!!$("name").value.trim() && Object.hasOwn(pointPairs(),$("name").value.trim());} catch {}
  $("removePair").disabled=!namedPair; $("cancelPoint").disabled=pending.length===0;
  $("cancel").disabled=!busy;
  const images=$("cameraMode").value==="images";
  const authored=images && $("cameraAuthor").checked;
  $("cameraImageControls").hidden=!images;
  $("cameraInputControl").hidden=authored;
  $("cameraAuthorFields").hidden=!authored;
  $("cameraAuthorRadiusControl").hidden=$("cameraAuthorModel").value!=="brown5_zero_skew";
  $("cameraInputLabel").textContent=images?"Image manifest":"Reference-coordinate input";
  $("cameraRun").disabled=busy || cameraBusy || sectionBusy || (!authored && !$("cameraInput").files.length) ||
    (images && (!$("cameraSheet").files.length || (!$("cameraImages").files.length && !$("cameraDirectory").files.length)));
  $("cameraCancel").disabled=!cameraBusy;
  $("cameraClearNoise").disabled=!$("cameraNoise").files.length;
  $("cameraUse").disabled=busy || cameraBusy || cameraResult?.accepted!==true;
  $("cameraActive").textContent=generatedCalibration?`Using the locally generated calibration for ${generatedCalibration.lensId}.`:"";
  const combined=$("sectionCombined").checked, calibrating=$("sectionMode").value==="calibrate";
  $("sectionDepthControls").hidden=combined;
  $("sectionGirthControls").hidden=calibrating; $("sectionTapeControls").hidden=!calibrating;
  $("sectionRun").textContent=calibrating?"Calibrate section shape factor":"Estimate girth";
  $("sectionRun").disabled=busy || cameraBusy || sectionBusy || !sectionSources.width ||
    (!combined && !sectionSources.depth) || !$("sectionConsent").checked;
  $("sectionCancel").disabled=!sectionBusy;
  $("sectionKeepWidth").disabled=busy || cameraBusy || sectionBusy || !photoRecords;
  $("sectionKeepDepth").disabled=busy || cameraBusy || sectionBusy || !photoRecords;
  $("sectionClear").disabled=!sectionSources.width && !sectionSources.depth;
  $("sectionWorkbench").disabled=busy || cameraBusy || sectionBusy || !sectionRecords;
  $("sectionMaterials").disabled=busy || cameraBusy || sectionBusy || !sectionRecords || !materialsTarget;
  $("sectionWidthSource").textContent=sectionSources.width?`Retained front/combined source: ${sectionSources.width.label}`:"No front-width records selected.";
  $("sectionDepthSource").textContent=sectionSources.depth?`Retained side source: ${sectionSources.depth.label}`:"No side-depth records selected.";
}
function kill() { worker?.terminate(); worker=null; busy=false; controls(); }
function revoke(urls) { urls.forEach(u=>URL.revokeObjectURL(u)); urls.length=0; }
function withdraw(source=false) {
  if(candidate) closePicker();
  if(source || ruler?.running || (ruler && ruler.options!==options())) clearRuler();
  photoRecords=null;
  $("sampleReading").textContent="";
  if(workbenchTransfer && workbenchTransfer.kind!=="section") workbenchTransfer.records=null;
  ++ticket; kill(); $("pointFile").value=""; $("optionsFile").value=""; revoke(resultUrls); $("downloads").replaceChildren();
  $("draftFile").value=""; revoke(draftUrls); $("draftDownloads").replaceChildren();
  $("result").hidden=true; $("report").textContent=""; $("values").replaceChildren(); $("error").textContent="";
  if(source) {
    scale=null; bitmap?.close(); bitmap=null; pending=[]; pointSource=null; revoke(sourceUrls);
    $("sourceDownloads").replaceChildren(); $("preview").hidden=true; $("scale").textContent="";
    $("points").value="{}"; $("clickStatus").textContent="";
  }
  controls();
}
function link(parent,bytes,name,mime,urls) {
  const a=document.createElement("a"), u=URL.createObjectURL(new Blob([bytes],{type:mime}));
  urls.push(u); a.href=u; a.download=name; a.textContent=name; parent.append(a);
}
function clearRuler() {
  ruler=null;
  revoke(rulerUrls); $("rulerDownloads").replaceChildren();
  $("rulerRows").replaceChildren(); $("rulerTable").hidden=true;
  $("rulerStatus").textContent="Set the check before marking the endpoints.";
  draw();
}
function pickingRuler() {
  return ruler && ruler.clicks.length<2*ruler.targets.length;
}
function rulerLabel() {
  const {span,repeat}=ruler.targets[Math.floor(ruler.clicks.length/2)];
  return (ruler.spans.length>1?`Span ${span} · `:"")+`Repeat ${repeat} of ${ruler.repeats}`;
}
function promptRuler() {
  $("rulerStatus").textContent=`${rulerLabel()}. Click the ${ruler.clicks.length%2?"second":"first"} reference mark on the photo.`;
  controls();
}
function startRuler() {
  if(!$("rulerRequired").checked || $("rulerStart").disabled) return;
  const repeats=Number($("rulerRepeats").value);
  // Rust reports lengths to tenths of a millimetre. Compare integer ticks at inclusive limits.
  const ticks=id=>Number($(id).value)*10;
  const spans=($("rulerSecond").checked?["","B"]:[""]).map(suffix=>({
    span:suffix||"A",instrument:$("rulerInstrument"+suffix).value.trim(),
    known:ticks("rulerLength"+suffix),limit:ticks("rulerLimit"+suffix)
  }));
  if(spans.some(s=>!s.instrument || ![s.known,s.limit].every(n=>Number.isSafeInteger(n) && n>0)) ||
     !Number.isInteger(repeats) || repeats<1 || repeats>10) {
    $("rulerStatus").textContent="Describe the instrument and marks for each span, enter positive lengths in 0.1 mm steps and choose 1 to 10 repeats.";
    return;
  }
  const targets=spans.flatMap(s=>Array.from({length:repeats},(_,i)=>({
    ...s,repeat:i+1,name:(s.span==="A"?"ruler_":"ruler_b_")+(i+1)
  })));
  withdraw();
  ruler={spans,targets,repeats,options:options(),clicks:[],passed:false};
  draw(); promptRuler();
}
function rulerPoints() {
  const pairs={};
  for(const [i,{name}] of ruler.targets.entries()) {
    // The independent span lies on the sheet plane even if the wearer does not.
    pairs[name]={points:ruler.clicks.slice(i*2,i*2+2),depth_offset_mm:0};
  }
  return JSON.stringify(pairs);
}
function finishRuler(report,points) {
  const {records}=JSON.parse(report);
  const {spans,targets,repeats,options}=ruler, dual=spans.length>1;
  const trials=targets.map(({name,known,limit,span,repeat})=>{
    const r=records.find(row=>row.name===name), ticks=r?.value_mm*10;
    if(records.length!==targets.length || !Number.isFinite(r?.value_mm) || !Number.isSafeInteger(ticks) || ticks<=0 ||
      !Number.isFinite(r.sigma_mm) || r.sigma_mm<0) throw Error("Incomplete known-length measurement. Check the marks and try again.");
    const delta=ticks-known;
    return {name,...(dual?{span,repeat}:{}),value_mm:r.value_mm,error_mm:delta/10,absolute_error_mm:Math.abs(delta)/10,
      conditional_sigma_mm:r.sigma_mm,passed:Math.abs(delta)<=limit};
  });
  const passed=trials.every(t=>t.passed);
  for(const [i,t] of trials.entries()) {
    const row=document.createElement("tr");
    const label=dual?`${t.span} · ${t.repeat}`:i+1;
    for(const v of [label,t.value_mm,t.error_mm,t.absolute_error_mm,t.conditional_sigma_mm,t.passed?"Pass":"Fail"]) {
      const cell=document.createElement("td"); cell.textContent=String(v); row.append(cell);
    }
    $("rulerRows").append(row);
  }
  // Retain exact inputs and native output, including any u64 bootstrap seed.
  const declarations=spans.map(({instrument,known,limit,span})=>({
    instrument,known_mm:known/10,max_error_mm:limit/10,
    ...(dual?{span,passed:trials.every(t=>t.span!==span || t.passed)}:{})
  }));
  const check={...(dual?{spans:declarations}:declarations[0]),repeats,trials,passed,
    built_in_example:isSleeve(activePhoto(),scale),
    scale:$("scale").textContent,points,options,report};
  link($("rulerDownloads"),JSON.stringify(check,null,2),"photo-ruler-check.json","application/json",rulerUrls);
  $("rulerTable").hidden=false;
  ruler.running=false; ruler.passed=passed;
  const failure=dual?"Failed span "+declarations.filter(s=>!s.passed).map(s=>s.span).join(" and "):"Check failed";
  $("rulerStatus").textContent=passed?"All repeats passed. Measure the named pairs separately.":
    failure+". Save this trial and review the reference and capture before using this photo.";
  status($("rulerStatus").textContent);
}
function draw() {
  if(!bitmap) return;
  const canvas=$("image"), c=canvas.getContext("2d"); c.drawImage(bitmap,0,0);
  const corners=scale.corners_px;
  if(Array.isArray(corners) && corners.length===4) {
    c.strokeStyle="#00cddd"; c.lineWidth=Math.max(2,canvas.width/400); c.beginPath();
    corners.forEach(([x,y],i)=>i?c.lineTo(x+.5,y+.5):c.moveTo(x+.5,y+.5)); c.closePath(); c.stroke();
  }
  const detected=scale.image_input?.charuco_detection?.reference_input?.corners || [], inliers=new Set(scale.inlier_ids || []);
  for(const {id,point_px:p} of detected) if(Array.isArray(p) && p.length===2 && p.every(Number.isFinite)) {
    c.strokeStyle=inliers.has(id)?"#00cddd":"#b66d00"; c.lineWidth=Math.max(2,canvas.width/600);
    c.beginPath(); c.arc(p[0]+.5,p[1]+.5,Math.max(4,canvas.width/250),0,2*Math.PI); c.stroke();
  }
  let pairs=[];
  if(!pickingRuler()) {
    try { pairs=Object.values(pointPairs()).map(p=>Array.isArray(p)?p:p?.points).filter(Array.isArray); } catch {}
  }
  const valid=p=>Array.isArray(p)&&p.length===2&&p.every(Number.isFinite);
  c.save(); c.setLineDash([canvas.width/130,canvas.width/210]);
  for(const pair of pairs) if(pair.length===2 && pair.every(valid)) {
    c.beginPath(); c.moveTo(pair[0][0]+.5,pair[0][1]+.5); c.lineTo(pair[1][0]+.5,pair[1][1]+.5);
    c.lineWidth=Math.max(2,canvas.width/400); c.strokeStyle="#ffe09a"; c.stroke();
  }
  c.restore();
  for(const p of [...pairs.flat(),...pending]) if(valid(p)) {
    c.beginPath(); c.arc(p[0]+.5,p[1]+.5,Math.max(3,canvas.width/195),0,2*Math.PI);
    c.fillStyle="#a53f22"; c.fill(); c.lineWidth=Math.max(1.5,canvas.width/650); c.strokeStyle="#fff8e6"; c.stroke();
  }
  // Hide previous picks during the next repeat so they do not guide it.
  if(ruler) {
    const clicks=ruler.clicks;
    const start=pickingRuler()?clicks.length-clicks.length%2:0;
    c.lineWidth=Math.max(2,canvas.width/350);
    for(let i=start;i<clicks.length;i++) {
      c.strokeStyle=ruler.targets[Math.floor(i/2)].span==="A"?"#d955ff":"#82ef5b";
      const [x,y]=clicks[i];
      c.beginPath(); c.arc(x+.5,y+.5,Math.max(5,canvas.width/140),0,2*Math.PI); c.stroke();
      if(i%2) {
        c.beginPath(); c.moveTo(clicks[i-1][0]+.5,clicks[i-1][1]+.5); c.lineTo(x+.5,y+.5); c.stroke();
      }
    }
  }
}
function options() {
  if(importedOptions!==null) return importedOptions;
  const num=(id)=>{const raw=$(id).value.trim();return raw===""?null:Number(raw);};
  return JSON.stringify({depth_offset_mm:num("depth"),camera_distance_mm:num("distance"),
    click_px:num("click"),sheet_level_sigma_deg:num("level"),bootstrap:num("bootstrap"),seed:0});
}
async function readJsonFile(file) {
  if(!file) return "";
  // Preserve the exact UTF-8 source, including a BOM (which the Rust JSON parser will reject).
  // Replacing invalid bytes or stripping a BOM would change the source identity before hashing.
  return new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer());
}
function bodyCaptureOtherBusy() {
  return bodyFitBusy || bodyTargetsBusy || bodyTargetsView!==null || bodyStartsBusy || bodyStartsPending ||
    bodyPointsBusy || bodyPointsPending || bodyReviewBusy || bodyReviewImageBusy || bodyPointsImageBusy;
}
function stopBodyCapture() {
  ++bodyCaptureTicket; bodyCaptureWorker?.terminate(); bodyCaptureWorker=null; bodyCaptureBusy=false;
  bodyCapturePendingImages.clear();
}
function clearBodyCapture(clearCatalogue=false) {
  stopBodyCapture(); revoke(bodyCaptureUrls); $("bodyCaptureDownloads").replaceChildren();
  $("bodyCaptureDiagnostics").textContent=""; $("bodyCaptureError").textContent="";
  const previous=bodyCaptureGenerated; bodyCaptureGenerated=null;
  if(previous && bodyPreparedSource?.inputFile===previous.file) {
    bodyPreparedSource=null; withdrawBodyTargets(); withdrawBodyStarts(); withdrawBodyPoints(); withdrawBodyFit();
    $("bodyFitStatus").textContent="Generated capture input withdrawn. Prepare a new capture or choose prepared observations.";
  }
  if(clearCatalogue) {
    bodyCaptureCatalogue=null; bodyCaptureModelFile=null; bodyCaptureRows={shapes:[],roots:[],joints:[],measurements:[]};
    bodyCaptureInputs=[]; $("bodyCaptureShapes").replaceChildren(); $("bodyCaptureRoots").replaceChildren();
    $("bodyCaptureJoints").replaceChildren(); $("bodyCaptureMeasurements").replaceChildren(); $("bodyCaptureModelSummary").textContent="";
  }
  controls();
}
function changeBodyCapture() {
  clearBodyCapture();
  $("bodyCaptureStatus").textContent="Capture sources or declarations changed. Prepare a new calibrated draft from the complete form.";
}
function capturedBodyImage(name) {
  const source=bodyCaptureGenerated;
  if(!source || source.modelFile!==$("bodyFitModel").files[0] || bodyInputFile()!==source.file) return null;
  return source.derivedFiles.get(name)?.file || (!source.rectified && source.originalFiles.get(name)) || null;
}
function captureImageIdentity(image) {
  if(!image || typeof image.image_name!=="string" || !/^rectified-[0-9a-f]{64}\.png$/.test(image.image_name) ||
      typeof image.image_sha256!=="string" || !/^[0-9a-f]{64}$/.test(image.image_sha256) ||
      !Array.isArray(image.image_size_px) || image.image_size_px.length!==2 ||
      image.image_size_px.some(value=>!Number.isSafeInteger(value) || value<2) ||
      image.image_size_px[0]*image.image_size_px[1]>16000000 || ![0,90,180,270].includes(image.rotation_cw_deg) ||
      typeof image.frame?.stream!=="string" || image.frame.timestamp_us!==0) {
    throw Error("The engine did not return a complete corrected capture image binding.");
  }
  return JSON.stringify([image.image_name,image.image_sha256,image.image_size_px,image.rotation_cw_deg,image.frame.stream,image.frame.timestamp_us]);
}
function captureNumber(value,label,lower=-Infinity,upper=Infinity) {
  const number=Number(value);
  if(typeof value!=="string" || !value.trim() || !Number.isFinite(number) || number<lower || number>upper) {
    throw Error("Enter a finite "+label+(Number.isFinite(lower) && Number.isFinite(upper)?" in "+lower+"…"+upper:"")+".");
  }
  return number;
}
function captureText(id,label,maximum=4096) {
  const value=$(id).value;
  if(!value.trim() || value.length>maximum || value.includes("\0")) throw Error("Enter "+label+" (up to "+maximum+" characters).");
  return value;
}
function captureOption(value,label) {
  const option=document.createElement("option"); option.value=value; option.textContent=label; return option;
}
function refreshCapturePhotoLenses() {
  bodyCaptureLensRows=[];$("bodyCapturePhotoLenses").replaceChildren();
  for(const file of Array.from($("bodyCaptureImages").files).slice(0,8)) {
    const group=document.createElement("fieldset"),legend=document.createElement("legend");legend.textContent=file.name;
    const row={file};group.append(legend);
    for(const [name,type,label] of [["enabled","checkbox","Use a different calibration for this photograph"],
      ["calibration","file","Checked calibration JSON"],["lens","text","Calibration lens ID"],
      ["rotation","select","Rotation already applied to stored pixels"]]) {
      const input=document.createElement(type==="select"?"select":"input"),wrapper=document.createElement("label");
      input.id=`body-capture-lens-${++bodyCaptureRowId}-${name}`;if(type!=="select")input.type=type;
      if(type==="file")input.accept=".json,application/json";
      if(name==="lens")input.maxLength=256;
      if(name==="rotation") {
        input.append(captureOption("","Choose recorded rotation"),...[0,90,180,270].map(value=>captureOption(String(value),value+"°")));
        input.value="";
      }
      wrapper.textContent=label+" ";wrapper.append(input);group.append(wrapper);row[name]=input;
      const current=()=>bodyCaptureLensRows.includes(row);
      const changed=()=>{if(current())changeBodyCapture();};
      input.addEventListener("change",changed);
      if(type==="text")input.addEventListener("input",changed);
      if(type==="file")for(const event of ["click","cancel"])input.addEventListener(event,()=>{
        if(!current())return;
        const pending=bodyCaptureBusy;stopBodyCapture();controls();
        if(pending)$("bodyCaptureStatus").textContent="Capture acquisition cancelled while choosing a calibration; prepare the current selection again.";
      });
    }
    bodyCaptureLensRows.push(row);$("bodyCapturePhotoLenses").append(group);
  }
  controls();
}
function captureCalibrationOverrides(images) {
  return bodyCaptureLensRows.filter(row=>row.enabled.checked).map(row=>{
    if(!images.includes(row.file))throw Error("The photograph selection changed; choose the images again before assigning lens overrides.");
    const file=row.calibration.files[0],lens_id=row.lens.value;
    if(!file || !Number.isSafeInteger(file.size) || file.size<1 || file.size>16*1024*1024) {
      throw Error("Choose a checked calibration up to 16 MiB for "+row.file.name+".");
    }
    if(!lens_id.trim() || lens_id.includes("\0") || new Blob([lens_id]).size>256) {
      throw Error("Enter the exact calibration lens ID for "+row.file.name+" (up to 256 UTF-8 bytes).");
    }
    const rotation_cw_deg=captureNumber(row.rotation.value,"recorded rotation for "+row.file.name);
    if(![0,90,180,270].includes(rotation_cw_deg))throw Error("Choose a recorded pixel rotation of 0, 90, 180 or 270 degrees for "+row.file.name+".");
    return {image:row.file.name,lens_id,rotation_cw_deg,file};
  });
}
function refreshCaptureNames() {
  if(!bodyCaptureCatalogue) return;
  for(const [id,kind,names,label] of [
    ["bodyCaptureShapeName","shapes",bodyCaptureCatalogue.catalogue.shapes.map(item=>item.name),"shape control"],
    ["bodyCaptureJointName","joints",bodyCaptureCatalogue.catalogue.joints.map(item=>item.name),"bone"],
    ["bodyCaptureMeasurementName","measurements",bodyCaptureCatalogue.catalogue.measurements,"tape measurement"]
  ]) {
    const select=$(id), selected=select.value, used=new Set(bodyCaptureRows[kind].map(row=>row.name));
    select.replaceChildren(captureOption("","Choose a "+label));
    const available=names.filter(name=>!used.has(name));
    for(const name of available) select.append(captureOption(name,name));
    select.value=available.includes(selected)?selected:"";
  }
  controls();
}
function addCaptureControl(kind,control) {
  const row={name:control.name,control}, fieldset=document.createElement("fieldset"), legend=document.createElement("legend");
  legend.textContent=control.name+(control.unit?" ("+control.unit+")":""); fieldset.append(legend); row.element=fieldset;
  const number=(key,label,value="")=>{
    const parent=document.createElement("label"), input=document.createElement("input");
    input.type="number"; input.step="any"; input.value=value; input.id="bodyCapture-"+(++bodyCaptureRowId)+"-"+key;
    parent.htmlFor=input.id; parent.textContent=label+" "; parent.append(input); fieldset.append(parent);
    input.addEventListener("input",changeBodyCapture); bodyCaptureInputs.push(input); row[key]=input; return input;
  };
  if(kind==="joints") {
    number("axisX","Local axis x"); number("axisY","Local axis y"); number("axisZ","Local axis z");
  }
  const label=document.createElement("label"), mode=document.createElement("select");
  label.textContent="Choice "; mode.append(captureOption("","Choose fixed or fitted"),
    captureOption("fixed","Fixed value"),captureOption("fit","Fit within explicit bounds"));
  label.append(mode); fieldset.append(label); row.mode=mode; bodyCaptureInputs.push(mode);
  number("value",kind==="joints"?"Fixed angle (rad)":"Fixed value",kind==="roots"?"0":"");
  number("lower","Exclusive lower fitting bound"); number("upper","Exclusive upper fitting bound");
  const updateMode=()=>controls();
  mode.value=kind==="roots"?"fixed":"";
  mode.addEventListener("change",()=>{changeBodyCapture();updateMode();});
  if(kind!=="roots") {
    const remove=document.createElement("button"); remove.type="button"; remove.textContent="Remove "+control.name;
    remove.onclick=()=>{
      if(bodyCaptureBusy || bodyCaptureOtherBusy()) return;
      changeBodyCapture(); bodyCaptureRows[kind]=bodyCaptureRows[kind].filter(item=>item!==row);
      $("bodyCapture"+(kind==="shapes"?"Shapes":"Joints")).replaceChildren(...bodyCaptureRows[kind].map(item=>item.element));
      bodyCaptureInputs=bodyCaptureInputs.filter(input=>!Object.values(row).includes(input) && input!==remove);
      refreshCaptureNames();
    };
    fieldset.append(remove); bodyCaptureInputs.push(remove);
  }
  bodyCaptureRows[kind].push(row);
  $("bodyCapture"+({shapes:"Shapes",roots:"Roots",joints:"Joints"}[kind])).append(fieldset);
}
function addCaptureMeasurement(name) {
  const row={name}, fieldset=document.createElement("fieldset"), legend=document.createElement("legend");
  legend.textContent=name; fieldset.append(legend); row.element=fieldset;
  const field=(key,label,element)=>{
    element.id="bodyCapture-"+(++bodyCaptureRowId)+"-"+key;
    const parent=document.createElement("label"); parent.htmlFor=element.id; parent.textContent=label+" ";
    parent.append(element); fieldset.append(parent); bodyCaptureInputs.push(element); row[key]=element;
    element.addEventListener(element.type==="number" || key==="evidence"?"input":"change",changeBodyCapture);
    return element;
  };
  for(const [key,label] of [["value_mm","Measured value (mm)"],["sigma_mm","Uncertainty σ (mm)"]]) {
    const input=document.createElement("input"); input.type="number"; input.step="any"; input.min=key==="sigma_mm"?"0.001":"0";
    if(key==="sigma_mm") input.max="1000";
    field(key,label,input);
  }
  const evidence=document.createElement("textarea"); evidence.maxLength=4096;
  field("evidence","Independent tape evidence and measurement definition",evidence);
  const partition=document.createElement("select");
  partition.append(captureOption("","Choose FIT or CHECK"),captureOption("fit","FIT — constrain shared shape"),
    captureOption("held_out","CHECK — independent validation"));
  field("partition","Role",partition);
  const remove=document.createElement("button"); remove.type="button"; remove.textContent="Remove "+name;
  remove.onclick=()=>{
    if(bodyCaptureBusy || bodyCaptureOtherBusy()) return;
    changeBodyCapture(); bodyCaptureRows.measurements=bodyCaptureRows.measurements.filter(item=>item!==row);
    $("bodyCaptureMeasurements").replaceChildren(...bodyCaptureRows.measurements.map(item=>item.element));
    bodyCaptureInputs=bodyCaptureInputs.filter(input=>!Object.values(row).includes(input) && input!==remove);
    refreshCaptureNames();
  };
  fieldset.append(remove); bodyCaptureInputs.push(remove);
  bodyCaptureRows.measurements.push(row); $("bodyCaptureMeasurements").append(fieldset);
}
function checkedCaptureCatalogue(text) {
  const value=JSON.parse(text), catalogue=value?.catalogue, hash=value?.model_sha256;
  const roots=["root_x_m","root_y_m","root_z_m","root_rx_rad","root_ry_rad","root_rz_rad"];
  if(value?.schema!=="ftx-body-capture-catalogue/1" || value.body_fitted!==false || typeof hash!=="string" || !/^[0-9a-f]{64}$/.test(hash) ||
      !catalogue || !Array.isArray(catalogue.shapes) || !catalogue.shapes.length || !Array.isArray(catalogue.roots) ||
      catalogue.roots.length!==6 || catalogue.roots.some((control,index)=>control.name!==roots[index]) ||
      !Array.isArray(catalogue.joints) || !Array.isArray(catalogue.measurements)) {
    throw Error("The engine did not return a complete source-bound model catalogue.");
  }
  for(const controls of [catalogue.shapes,catalogue.roots]) {
    if(new Set(controls.map(control=>control.name)).size!==controls.length || controls.some(control=>
        typeof control.name!=="string" || !control.name || typeof control.unit!=="string" ||
        ![control.lower,control.upper,control.default_value].every(Number.isFinite) || control.lower>=control.upper)) {
      throw Error("The model catalogue contains invalid control bounds.");
    }
  }
  if(new Set(catalogue.joints.map(joint=>joint.name)).size!==catalogue.joints.length ||
      catalogue.joints.some(joint=>typeof joint.name!=="string" || !joint.name)) throw Error("The model catalogue contains invalid joint names.");
  if(new Set(catalogue.measurements).size!==catalogue.measurements.length ||
      catalogue.measurements.some(name=>typeof name!=="string" || !name.trim() || new Blob([name]).size>4096)) {
    throw Error("The model catalogue contains invalid tape measurement names.");
  }
  return value;
}
async function loadBodyCaptureCatalogue() {
  if(bodyCaptureBusy || bodyCaptureOtherBusy()) return;
  const modelFile=$("bodyFitModel").files[0];
  clearBodyCapture(true); const id=bodyCaptureTicket;
  const fail=error=>{
    if(id!==bodyCaptureTicket) return;
    stopBodyCapture(); $("bodyCaptureError").textContent=String(error.message || error);
    $("bodyCaptureStatus").textContent="Model controls were not loaded."; controls();
  };
  try {
    if(!modelFile || !Number.isSafeInteger(modelFile.size) || modelFile.size<1 || modelFile.size>512*1024*1024) {
      throw Error("Choose the exact converted model, up to 512 MiB.");
    }
    bodyCaptureBusy=true; controls(); $("bodyCaptureStatus").textContent="Reading the converted model and checking its available controls…";
    const model=await modelFile.arrayBuffer(); if(id!==bodyCaptureTicket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyCaptureWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyCaptureWorker || m.request!==bodyCaptureTicket) return;
      if(m.type==="progress") {$("bodyCaptureStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      if(m.type!=="result") return;
      try {
        const view=checkedCaptureCatalogue(m.report);
        stopBodyCapture(); bodyCaptureCatalogue=view; bodyCaptureModelFile=modelFile;
        for(const root of view.catalogue.roots) addCaptureControl("roots",root);
        $("bodyCaptureDefaults").textContent=view.catalogue.shapes.map(control=>control.name+": "+control.default_value+" "+control.unit).join("\n");
        $("bodyCaptureModelSummary").textContent="Checked model SHA-256: "+view.model_sha256;
        refreshCaptureNames();
        $("bodyCaptureStatus").textContent="Declare age, gender, shared shape controls and per-frame pose controls, then prepare the calibrated draft.";
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyCaptureWorker)fail(error);};
    current.postMessage({request:id,op:"body-capture-catalogue",model},[model]);
  } catch(error) {fail(error);}
}
function captureChoice(row) {
  const mode=row.mode.value, label=row.name;
  if(mode==="fixed") return {mode,value:captureNumber(row.value.value,label+" fixed value",row.control.lower,row.control.upper)};
  if(mode!=="fit") throw Error("Choose fixed or fitted for "+label+".");
  const lower=captureNumber(row.lower.value,label+" lower bound",row.control.lower,row.control.upper);
  const upper=captureNumber(row.upper.value,label+" upper bound",row.control.lower,row.control.upper);
  if(lower>=upper) throw Error("The lower fitting bound must be below the upper bound for "+label+".");
  return {mode,lower,upper};
}
function captureDeclarations(images,calibratedOverrides=false) {
  if(!bodyCaptureCatalogue || bodyCaptureModelFile!==$("bodyFitModel").files[0]) throw Error("Load the controls for this exact model first.");
  const heldText=captureText("bodyCaptureHeldOut","predeclared held-out corner IDs"), parts=heldText.split(",").map(value=>value.trim());
  if(parts.some(value=>!/^\d+$/.test(value) || !Number.isSafeInteger(Number(value)))) throw Error("Enter held-out corner IDs as comma-separated nonnegative integers.");
  const held_out_corner_ids=parts.map(Number);
  if(new Set(held_out_corner_ids).size!==held_out_corner_ids.length) throw Error("Held-out corner IDs must be unique.");
  if(held_out_corner_ids.length<4) throw Error("Declare at least four held-out corner IDs and leave at least four other corners for fitting.");
  const rotation_cw_deg=captureNumber($("bodyCaptureRotation").value,"recorded rotation");
  if(![0,90,180,270].includes(rotation_cw_deg)) throw Error("Choose a recorded pixel rotation of 0, 90, 180 or 270 degrees.");
  const manifest={schema:calibratedOverrides?"ftx-body-photo-capture/2":"ftx-body-photo-capture/1",images:images.map(file=>file.name),
    lens_id:captureText("bodyCaptureLens","the calibration lens ID",256),
    rotation_cw_deg,reference_id:captureText("bodyCaptureReference","a stationary reference ID",256),
    held_out_corner_ids,board_bottom_left_xz_m:[
      captureNumber($("bodyCaptureOriginX").value,"board origin x in metres"),
      captureNumber($("bodyCaptureOriginZ").value,"board origin z in metres")],
    stationary_upright_evidence:captureText("bodyCaptureStationary","stationary upright sheet evidence")};
  if($("bodyCaptureRectify").checked) manifest.rectify=true;
  const shapes=bodyCaptureRows.shapes.map(row=>({name:row.name,choice:captureChoice(row)}));
  const roots=bodyCaptureRows.roots.map(row=>({name:row.name,choice:captureChoice(row)}));
  const joints=bodyCaptureRows.joints.map(row=>({bone:row.name,
    axis:[captureNumber(row.axisX.value,row.name+" local axis x"),captureNumber(row.axisY.value,row.name+" local axis y"),
      captureNumber(row.axisZ.value,row.name+" local axis z")],choice:captureChoice(row)}));
  const shapeCount=shapes.filter(item=>item.choice.mode==="fit").length;
  const poseCount=[...roots,...joints].filter(item=>item.choice.mode==="fit").length;
  if(shapeCount<1 || shapeCount>12 || poseCount>18 || shapeCount+poseCount*images.length>128) {
    throw Error("Choose 1–12 fitted shape controls and at most 18 fitted root/joint controls, with at most 128 values across all photographs. All roots and joints may instead stay explicitly fixed.");
  }
  const choices={schema:"ftx-body-photo-choices/1",model_sha256:bodyCaptureCatalogue.model_sha256,
    model:{age_years:captureNumber($("bodyCaptureAge").value,"age in years",0,110),
      gender:captureNumber($("bodyCaptureGender").value,"model gender coefficient",0,1),shapes,roots,joints},
    metric_scale_source:captureText("bodyCaptureScale","the metric scale source"),
    observation_evidence:captureText("bodyCaptureEvidence","capture and wearer evidence"),measurements:[]};
  if(bodyCaptureRows.measurements.length>32) throw Error("Declare at most 32 independent tape measurements.");
  choices.measurements=bodyCaptureRows.measurements.map(row=>{
    if(!bodyCaptureCatalogue.catalogue.measurements.includes(row.name)) throw Error("Choose an available tape measurement.");
    const value_m=captureNumber(row.value_mm.value,row.name+" measured value in mm")/1000;
    const sigma_m=captureNumber(row.sigma_mm.value,row.name+" uncertainty in mm",0.001,1000)/1000;
    if(value_m<=0) throw Error("The measured value for "+row.name+" must be positive.");
    const evidence=row.evidence.value, partition=row.partition.value;
    if(!evidence.trim() || evidence.includes("\0") || new Blob([evidence]).size>4096) {
      throw Error("Enter independent tape evidence for "+row.name+" (up to 4096 UTF-8 bytes).");
    }
    if(!["fit","held_out"].includes(partition)) throw Error("Choose FIT or CHECK for "+row.name+".");
    return {name:row.name,value_m,sigma_m,evidence,partition};
  });
  const result={manifest:JSON.stringify(manifest),choices:JSON.stringify(choices)};
  if(new Blob([result.manifest]).size>256*1024 || new Blob([result.choices]).size>256*1024) throw Error("Capture declarations exceed 256 KiB.");
  return result;
}
async function runBodyCapture() {
  if(bodyCaptureBusy || bodyCaptureOtherBusy()) return;
  const modelFile=$("bodyFitModel").files[0], calibrationFile=$("bodyCaptureCalibration").files[0], sheetFile=$("bodyCaptureSheet").files[0];
  const images=Array.from($("bodyCaptureImages").files);
  const rectify=$("bodyCaptureRectify").checked===true;
  let id=bodyCaptureTicket;
  const fail=error=>{
    if(id!==bodyCaptureTicket) return;
    stopBodyCapture(); $("bodyCaptureError").textContent=String(error.message || error);
    $("bodyCaptureStatus").textContent="No new capture draft was published. Correct the sources or declarations and try again."; controls();
  };
  try {
    if(!modelFile || !Number.isSafeInteger(modelFile.size) || modelFile.size<1 || modelFile.size>512*1024*1024 ||
        !calibrationFile || calibrationFile.size<1 || calibrationFile.size>16*1024*1024 ||
        !sheetFile || sheetFile.size<1 || sheetFile.size>256*1024 || images.length<2 || images.length>8) {
      throw Error("Choose 2–8 photographs, the model up to 512 MiB, calibration up to 16 MiB and sheet sidecar up to 256 KiB.");
    }
    if(images.some(file=>!Number.isSafeInteger(file.size) || file.size<1 || file.size>64*1024*1024 ||
        typeof file.name!=="string" || !file.name || file.name.length>4096 || /[/\\\0]/.test(file.name)) ||
        new Set(images.map(file=>file.name)).size!==images.length) {
      throw Error("Choose distinct original image filenames, up to 64 MiB per photograph.");
    }
    const overrides=captureCalibrationOverrides(images);
    if(overrides.length && calibrationFile.size+overrides.reduce((sum,row)=>sum+row.file.size,0)>16*1024*1024) {
      throw Error("Default and per-photo calibration sources together must fit within 16 MiB.");
    }
    const {manifest,choices}=captureDeclarations(images,overrides.length>0), modelHash=bodyCaptureCatalogue.model_sha256;
    clearBodyCapture(); id=bodyCaptureTicket;
    // Beginning a new capture explicitly replaces the selected prepared source. A later cancellation
    // or source edit must not silently expose an older manual input beneath this draft.
    $("bodyFitInput").value=""; bodyPreparedSource=null;
    withdrawBodyTargets(); withdrawBodyStarts(); withdrawBodyPoints(); withdrawBodyFit();
    bodyCaptureBusy=true; controls(); $("bodyCaptureStatus").textContent="Reading the calibration and printed-sheet declaration…";
    const calibration=await readJsonFile(calibrationFile); if(id!==bodyCaptureTicket) return;
    const sheet=await readJsonFile(sheetFile); if(id!==bodyCaptureTicket) return;
    const overrideSources=[];
    for(const row of overrides) {
      const calibration_json=await readJsonFile(row.file);if(id!==bodyCaptureTicket)return;
      if(new Blob([calibration_json]).size!==row.file.size)throw Error("The calibration for "+row.image+" changed while it was being read.");
      overrideSources.push({image:row.image,lens_id:row.lens_id,rotation_cw_deg:row.rotation_cw_deg,calibration_json});
    }
    const calibrations=overrides.length?JSON.stringify({schema:"ftx-body-photo-calibrations/1",overrides:overrideSources}):null;
    if(calibrations!==null && new Blob([manifest,calibration,sheet,calibrations]).size>16*1024*1024) {
      throw Error("Complete default and per-photo capture source documents exceed 16 MiB.");
    }
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyCaptureWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyCaptureWorker || m.request!==bodyCaptureTicket) return;
      if(m.type==="progress") {$("bodyCaptureStatus").textContent=m.text;return;}
      if(m.type==="body-capture-image") {
        try {
          if(!rectify || !images.some(file=>file.name===m.sourceImage) || bodyCapturePendingImages.has(m.sourceImage) ||
              !(m.png instanceof ArrayBuffer) || !m.png.byteLength || m.png.byteLength>128*1024*1024) {
            throw Error("The engine returned an unexpected or incomplete corrected photograph.");
          }
          const identity=captureImageIdentity(m.image);
          const file=Object.assign(new Blob([m.png],{type:"image/png"}),{name:m.image.image_name});
          bodyCapturePendingImages.set(m.sourceImage,{file,image:m.image,identity});
        } catch(error) {fail(error);}
        return;
      }
      if(m.type==="body-capture-view") {
        $("bodyCaptureStatus").textContent="Checked photograph "+m.done+"/"+m.total+": "+m.image;
        $("bodyCaptureDiagnostics").textContent+=JSON.stringify(m.diagnostics)+"\n"; return;
      }
      if(m.type==="error") {fail(m.message);return;}
      if(m.type!=="result") return;
      try {
        if(typeof m.report!=="string" || new Blob([m.report]).size>16*1024*1024) throw Error("Capture result exceeds 16 MiB.");
        const view=JSON.parse(m.report);
        if(view.schema!==(calibrations!==null?"ftx-body-photo-capture-result/3":rectify?"ftx-body-photo-capture-result/2":"ftx-body-photo-capture-result/1") || view.status!=="CAPTURE_DRAFT" || view.body_fitted!==false ||
            view.start_count!==0 || view.frame_count!==images.length || typeof view.input!=="string" ||
            new Blob([view.input]).size>16*1024*1024 || !/^[0-9a-f]{64}$/.test(view.input_sha256) ||
            view.model_sha256!==modelHash || !view.acquisition) {
          throw Error("The engine did not return a complete source-bound capture draft.");
        }
        if(calibrations!==null) {
          const retained=view.acquisition.calibration_overrides,declared=JSON.parse(manifest);
          if(view.acquisition.calibration_overrides_json!==calibrations ||
              retained?.schema!=="ftx-body-photo-calibrations/1" || !Array.isArray(retained.overrides) ||
              retained.overrides.length!==overrideSources.length ||
              !/^[0-9a-f]{64}$/.test(view.acquisition.calibration_overrides_sha256) ||
              !Array.isArray(view.acquisition.frames) || view.acquisition.frames.length!==images.length ||
              retained.overrides.some((row,index)=>["image","lens_id","rotation_cw_deg","calibration_json"]
                .some(key=>row?.[key]!==overrideSources[index][key]))) {
            throw Error("The capture did not retain the exact per-photo calibration sources.");
          }
          for(const [index,frame] of view.acquisition.frames.entries()) {
            const override=overrideSources.find(row=>row.image===images[index].name),effective=override || declared;
            const binding=frame.calibration;
            if(frame.image!==images[index].name || binding?.lens_id!==effective.lens_id ||
                binding.rotation_cw_deg!==effective.rotation_cw_deg || binding.source!==(override?"image_override":"shared_default") ||
                !/^[0-9a-f]{64}$/.test(binding.calibration_sha256) ||
                (!override && binding.calibration_sha256!==view.acquisition.calibration_sha256) ||
                !Array.isArray(binding.image_size_px) || binding.image_size_px.length!==2 ||
                binding.image_size_px.some(value=>!Number.isSafeInteger(value) || value<2) ||
                binding.image_size_px[0]*binding.image_size_px[1]>16000000) {
              throw Error("A photograph's calibrated lens binding does not match the requested capture.");
            }
          }
        }
        const derivedFiles=new Map();
        if(rectify) {
          if(!Array.isArray(view.acquisition.frames) || view.acquisition.frames.length!==images.length || bodyCapturePendingImages.size!==images.length) {
            throw Error("The corrected capture is missing one or more source-bound PNG files.");
          }
          for(const [index,frame] of view.acquisition.frames.entries()) {
            const pending=bodyCapturePendingImages.get(images[index].name), correction=frame.rectification, image=correction?.image;
            if(frame.image!==images[index].name || correction?.schema!=="ftx-capture-rectification/1" ||
                captureImageIdentity(image)!==pending?.identity || image.image_name!=="rectified-"+frame.image_sha256+".png" ||
                image.frame.stream!=="still-image:"+frame.image_sha256 || derivedFiles.has(image.image_name)) {
              throw Error("The corrected photograph does not match the completed capture binding.");
            }
            derivedFiles.set(image.image_name,pending);
          }
        } else if(bodyCapturePendingImages.size || view.acquisition.frames?.some(frame=>frame.rectification)) {
          throw Error("The engine corrected capture pixels without the requested option.");
        }
        const file=Object.assign(new Blob([view.input],{type:"application/json"}),{name:"body-fit-input-stills.json"});
        stopBodyCapture(); bodyCaptureGenerated={file,modelFile,report:m.report,input:view.input,
          input_sha256:view.input_sha256,model_sha256:view.model_sha256,rectified:rectify,derivedFiles,
          originalFiles:new Map(images.map(file=>[file.name,file]))};
        bodyPreparedSource=null; keepBodyInput(view,view.input,file,modelFile);
        link($("bodyCaptureDownloads"),view.input,"body-fit-input-stills.json","application/json",bodyCaptureUrls);
        link($("bodyCaptureDownloads"),m.report,"body-photo-capture.json","application/json",bodyCaptureUrls);
        for(const {file} of derivedFiles.values()) link($("bodyCaptureDownloads"),file,file.name,"image/png",bodyCaptureUrls);
        if(rectify || calibrations!==null) {
          link($("bodyCaptureDownloads"),manifest,"body-photo-manifest.json","application/json",bodyCaptureUrls);
          link($("bodyCaptureDownloads"),choices,"body-photo-choices.json","application/json",bodyCaptureUrls);
          link($("bodyCaptureDownloads"),calibration,"body-photo-calibration.json","application/json",bodyCaptureUrls);
          link($("bodyCaptureDownloads"),sheet,"body-photo-sheet.json","application/json",bodyCaptureUrls);
        }
        if(calibrations!==null) {
          link($("bodyCaptureDownloads"),calibrations,"body-photo-calibrations.json","application/json",bodyCaptureUrls);
          for(const [index,row] of overrideSources.entries()) {
            link($("bodyCaptureDownloads"),row.calibration_json,`body-photo-calibration-override-${index+1}.json`,"application/json",bodyCaptureUrls);
          }
        }
        $("bodyCaptureDiagnostics").textContent=m.report;
        $("bodyCaptureStatus").textContent="Prepared "+view.frame_count+" calibrated source-bound frames. "+
          (rectify?"Corrected photographs are ready below. Review the cropped views before marking landmarks or silhouettes, and download the PNG copies with the input. ":"")+
          "Declare anatomical model targets, observe image points or silhouettes, then author at least two distinct starts.";
        $("bodyFitStatus").textContent="The generated capture draft is active. It contains no inferred targets or starting values; continue with the editors below.";
        controls();
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyCaptureWorker)fail(error);};
    // File handles cross the worker boundary; each photo is read and decoded only when its turn arrives.
    current.postMessage({request:id,op:"body-photo-capture",manifest,calibration,...(calibrations!==null?{calibrations}:{}),sheet,choices,modelFile,
      images:images.map(file=>({id:file.name,file}))});
  } catch(error) {fail(error);}
}
function bodyInputFile() {
  return $("bodyFitInput").files[0] ||
    (bodyCaptureGenerated?.modelFile===$("bodyFitModel").files[0]?bodyCaptureGenerated.file:null);
}
function bodyInputText(file) {
  // All authoring stages publish one exact native snapshot; never parse/rewrite its frame IDs in JS.
  if(bodyPreparedSource && file===bodyPreparedSource.inputFile && $("bodyFitModel").files[0]===bodyPreparedSource.modelFile) {
    return Promise.resolve(bodyPreparedSource.input);
  }
  return readJsonFile(file);
}
function keepBodyInput(view,input,inputFile,modelFile) {
  bodyPreparedSource ??= {original:input,inputFile,modelFile};
  Object.assign(bodyPreparedSource,{input:view.input,input_sha256:view.input_sha256,model_sha256:view.model_sha256,
    start_count:view.start_count ?? view.starts.length});
}
function resetBodyInput() {
  bodyPreparedSource=null;
  if(bodyCaptureGenerated && bodyInputFile()===bodyCaptureGenerated.file) {
    const source=bodyCaptureGenerated;
    keepBodyInput({...source,start_count:0},source.input,source.file,source.modelFile);
  }
  withdrawBodyTargets(); withdrawBodyStarts(); withdrawBodyPoints(); withdrawBodyFit();
  $("bodyFitStatus").textContent="Original selected input restored. Target, observation and start edits, previews and previous fits withdrawn.";
}
function stopBodyTargets() {
  ++bodyTargetsTicket; bodyTargetsWorker?.terminate(); bodyTargetsWorker=null; bodyTargetsBusy=false;
}
function withdrawBodyTargets() {
  stopBodyTargets(); bodyTargetsView=null; bodyTargetsSource=null; bodyTargetsToken=null;
  $("bodyTargetsFrame").onload=null; $("bodyTargetsFrame").srcdoc="";
  revoke(bodyTargetsUrls); $("bodyTargetsDownloads").replaceChildren();
  $("bodyTargetsError").textContent="";
  $("bodyTargetsStatus").textContent="Open the current prepared input and exact model to declare targets.";
  controls();
}
async function runBodyTargets(annotations=null) {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || bodyPointsBusy || bodyPointsPending ||
      (annotations && !bodyTargetsView) || (!annotations && bodyTargetsView)) return;
  const inputFile=bodyInputFile(), modelFile=$("bodyFitModel").files[0];
  stopBodyTargets(); const id=bodyTargetsTicket;
  const fail=error=>{
    if(id!==bodyTargetsTicket)return;
    stopBodyTargets(); $("bodyTargetsError").textContent=String(error.message || error);
    $("bodyTargetsStatus").textContent="Targets were not applied. Correct them in the picker or close it."; controls();
  };
  try {
    if(!inputFile || inputFile.size>16*1024*1024 || !modelFile || !modelFile.size || modelFile.size>512*1024*1024 ||
        (annotations && (inputFile!==bodyTargetsSource.inputFile || modelFile!==bodyTargetsSource.modelFile))) {
      throw Error("Choose the prepared input up to 16 MiB and its exact converted model up to 512 MiB.");
    }
    const edits=annotations?JSON.stringify({input_sha256:annotations.source_input_sha256,
      model_sha256:annotations.model_sha256,keypoints:annotations.keypoints}):"";
    withdrawBodyFit(); withdrawBodyStarts(); withdrawBodyPoints();
    revoke(bodyTargetsUrls); $("bodyTargetsDownloads").replaceChildren(); $("bodyTargetsError").textContent="";
    bodyTargetsBusy=true; controls(); $("bodyTargetsStatus").textContent="Reading the exact source and model for anatomical target authoring…";
    const input=annotations?bodyTargetsView.input:await bodyInputText(inputFile);
    if(id!==bodyTargetsTicket)return;
    const model=await modelFile.arrayBuffer(); if(id!==bodyTargetsTicket)return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyTargetsWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyTargetsWorker || m.request!==bodyTargetsTicket)return;
      if(m.type==="progress") {$("bodyTargetsStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      try {
        const view=JSON.parse(m.report);
        if(view.schema!=="ftx-body-target-authoring/1" || view.body_fitted!==false || typeof view.input!=="string" ||
            new Blob([view.input]).size>16*1024*1024 || !Number.isSafeInteger(view.start_count) || view.start_count<0 || view.start_count>4 ||
            !Number.isSafeInteger(view.target_count) || view.target_count<0 || view.target_count>128 ||
            [view.original_input_sha256,view.input_sha256,view.model_sha256].some(h=>typeof h!=="string" || !/^[0-9a-f]{64}$/.test(h)) ||
            (!annotations && (view.input!==input || view.original_input_sha256!==view.input_sha256 || typeof view.editor_html!=="string")) ||
            (annotations && (view.original_input_sha256!==bodyTargetsView.input_sha256 || view.model_sha256!==bodyTargetsView.model_sha256 || !view.target_count))) {
          throw Error("The engine did not return a complete source-bound target authoring result.");
        }
        stopBodyTargets(); keepBodyInput(view,input,inputFile,modelFile);
        if(annotations) {
          withdrawBodyTargets();
          link($("bodyTargetsDownloads"),view.input,"body-fit-input-edited.json","application/json",bodyTargetsUrls);
          $("bodyTargetsStatus").textContent=`Applied ${view.target_count} checked model targets. Continue with observations, starting values and fitting.`;
          $("bodyFitStatus").textContent="Model targets applied to the current prepared input. Previous fitted bodies and previews were withdrawn.";
        } else {
          bodyTargetsView=view; bodyTargetsSource={inputFile,modelFile};
          bodyTargetsToken=Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,"0")).join("");
          const token=bodyTargetsToken, frame=$("bodyTargetsFrame");
          frame.onload=()=>{if(token===bodyTargetsToken && bodyTargetsView===view)
            frame.contentWindow.postMessage({type:"ftx-body-target-connect",token},"*");};
          frame.srcdoc=view.editor_html;
          $("bodyTargetsStatus").textContent="Choose explicit model locations in the picker, then use its return button to check and apply all targets.";
        }
        controls();
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyTargetsWorker)fail(error);};
    current.postMessage({request:id,op:"body-fit-targets",model,input,edits},[model]);
  } catch(error) {fail(error);}
}
function copyBodyStarts(starts) {
  return starts.map(start=>({shape:[...start.shape],poses:start.poses.map(pose=>({frame_index:pose.frame_index,values:[...pose.values]}))}));
}
function copyBodyFixedPoses(frames) {
  return frames.map(frame=>({
    frame_index:frame.frame_index,
    values:Object.fromEntries(Object.entries(frame.fixed_pose?.values ?? {}).map(([name,value])=>[name,Object.is(value,-0)?"-0":String(value)])),
    evidence:frame.fixed_pose?.evidence ?? "",
  }));
}
function validFixedNumber(raw,parameter) {
  if(typeof raw==="string" && !raw.trim()) return null;
  const value=Number(raw);
  if(!Number.isFinite(value) || value<=parameter.lower || value>=parameter.upper) return null;
  return value;
}
function checkedFixedPose(fixed,parameters=null,poseValues=null) {
  if(!fixed || typeof fixed!=="object" || Array.isArray(fixed) || Object.keys(fixed).some(key=>!["values","evidence"].includes(key)) ||
      typeof fixed.evidence!=="string" || !fixed.evidence.trim() || new Blob([fixed.evidence]).size>4096 ||
      !fixed.values || typeof fixed.values!=="object" || Array.isArray(fixed.values) || !Object.keys(fixed.values).length) {
    return false;
  }
  return Object.entries(fixed.values).every(([name,value])=>{
    if(typeof value!=="number" || !Number.isFinite(value)) return false;
    if(!parameters) return true;
    const index=parameters.findIndex(p=>p.name===name);
    if(index<0) return false;
    const parameter=parameters[index];
    if(value<=parameter.lower || value>=parameter.upper) return false;
    return !poseValues || poseValues[index]===value;
  });
}
function bodyStartsFixedChanged() {
  if(!bodyStartsView || !bodyStartsFixedDraft.length) return false;
  return bodyStartsView.frames.some((frame,index)=>{
    const draft=bodyStartsFixedDraft[index];
    const origValues=frame.fixed_pose?.values ?? {}, origKeys=Object.keys(origValues).sort();
    const draftValues=draft?.values ?? {}, draftKeys=Object.keys(draftValues).sort();
    if(origKeys.length!==draftKeys.length || origKeys.some((key,i)=>key!==draftKeys[i])) return true;
    if(!draftKeys.length) return false;
    if((draft.evidence ?? "")!==(frame.fixed_pose?.evidence ?? "")) return true;
    return draftKeys.some(name=>{
      const parameter=bodyStartsView.pose.find(p=>p.name===name);
      const value=parameter?validFixedNumber(draftValues[name],parameter):null;
      return value===null || value!==origValues[name];
    });
  });
}
function bodyStartsFixedMismatches() {
  let mismatches=0, invalidFixedCount=0, fixedCount=0;
  if(!bodyStartsView) return {mismatches,invalidFixedCount,fixedCount};
  for(const frame of bodyStartsView.frames) {
    const draft=bodyStartsFixedDraft[frame.frame_index];
    if(!draft) continue;
    for(const [paramIndex,parameter] of bodyStartsView.pose.entries()) {
      if(!Object.hasOwn(draft.values,parameter.name)) continue;
      ++fixedCount;
      const fixed=validFixedNumber(draft.values[parameter.name],parameter);
      if(fixed===null) {++invalidFixedCount; continue;}
      for(const start of bodyStartsDraft) {
        const pose=start.poses.find(p=>p.frame_index===frame.frame_index);
        const raw=pose?.values[paramIndex];
        const current=typeof raw==="string" && !raw.trim()?NaN:Number(raw);
        if(!Number.isFinite(current) || current!==fixed) ++mismatches;
      }
    }
  }
  return {mismatches,invalidFixedCount,fixedCount};
}
function stopBodyStarts() {
  ++bodyStartsTicket; bodyStartsWorker?.terminate(); bodyStartsWorker=null; bodyStartsBusy=false;
}
function withdrawBodyStartsDownloads() {
  revoke(bodyStartsUrls); $("bodyStartsDownloads").replaceChildren();
}
function bodyStartsDownload() {
  withdrawBodyStartsDownloads();
  if(bodyStartsView && !bodyStartsPending && !bodyStartsBusy) {
    const name=bodyStartsView.input===bodyPreparedSource.original?"body-fit-input-original.json":"body-fit-input-edited.json";
    link($("bodyStartsDownloads"),bodyStartsView.input,name,"application/json",bodyStartsUrls);
  }
}
function withdrawBodyStarts() {
  stopBodyStarts(); withdrawBodyStartsDownloads();
  bodyStartsSource=null; bodyStartsView=null; bodyStartsDraft=[]; bodyStartsFixedDraft=[]; bodyStartsInputs=[]; bodyStartsFixedInputs=[]; bodyStartsPending=false; bodyStartsSelected=0;
  $("bodyStartsFields").replaceChildren(); $("bodyStartsFixedPoses").replaceChildren(); $("bodyStartsSelect").replaceChildren();
  $("bodyStartsReconcileStatus").textContent="";
  $("bodyStartsError").textContent="";
  $("bodyStartsStatus").textContent="Load the selected prepared input to edit its starts.";
  controls();
}
function pendingBodyStarts() {
  withdrawBodyTargets();
  stopBodyStarts();
  bodyStartsPending=true; withdrawBodyStartsDownloads(); withdrawBodyFit();
  $("bodyStartsError").textContent="";
  $("bodyStartsStatus").textContent="Pending starting values or fixed pose constraints: check and apply edits, or cancel. Previous fit results and previews are withdrawn.";
  $("bodyFitStatus").textContent="Starting values or fixed pose constraints changed; apply or cancel pending edits before previewing or fitting.";
  controls();
}
function renderBodyStartsFixedPoses() {
  const container=$("bodyStartsFixedPoses");
  container.replaceChildren(); bodyStartsFixedInputs=[];
  if(!bodyStartsView || !bodyStartsView.pose.length) return;
  for(const frame of bodyStartsView.frames) {
    const draft=bodyStartsFixedDraft[frame.frame_index];
    const fixedNames=Object.keys(draft.values);
    const fieldset=document.createElement("fieldset"), legend=document.createElement("legend");
    legend.textContent=`${frame.label} — fixed pose constraints`;
    const summary=document.createElement("p");
    summary.textContent=fixedNames.length===bodyStartsView.pose.length
      ? `${fixedNames.length} of ${bodyStartsView.pose.length} pose controls fixed (fully fixed frame; all FIT/CHECK observations still apply).`
      : `${fixedNames.length} of ${bodyStartsView.pose.length} pose controls fixed.`;
    fieldset.append(legend,summary);
    bodyStartsView.pose.forEach((parameter,index)=>{
      const row=document.createElement("div");
      const toggleLabel=document.createElement("label"), toggle=document.createElement("input"), toggleText=document.createElement("span");
      toggle.type="checkbox"; toggle.id=`bodyFixed-toggle-${frame.frame_index}-${index}`; toggleLabel.htmlFor=toggle.id;
      toggle.checked=Object.hasOwn(draft.values,parameter.name);
      toggleText.textContent=`Fix ${parameter.name} (${parameter.unit}) `;
      toggleLabel.append(toggle,toggleText);
      const valueLabel=document.createElement("label"), valueInput=document.createElement("input"), valueText=document.createElement("span");
      valueInput.type="number"; valueInput.step="any"; valueInput.min=String(parameter.lower); valueInput.max=String(parameter.upper);
      valueInput.id=`bodyFixed-value-${frame.frame_index}-${index}`; valueLabel.htmlFor=valueInput.id;
      valueInput.value=toggle.checked?String(draft.values[parameter.name]):"";
      valueText.textContent=`Fixed value (${parameter.lower} < value < ${parameter.upper}) `;
      valueLabel.append(valueText,valueInput);
      toggle.addEventListener("change",()=>{
        if(bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
        if(toggle.checked) {
          const currentStart=bodyStartsDraft[bodyStartsSelected];
          const raw=currentStart?.poses.find(p=>p.frame_index===frame.frame_index)?.values[index];
          const valid=raw===undefined?null:validFixedNumber(raw,parameter);
          draft.values[parameter.name]=valid!==null?(Object.is(valid,-0)?"-0":String(valid)):"";
        } else {
          delete draft.values[parameter.name];
        }
        pendingBodyStarts(); renderBodyStarts();
      });
      valueInput.addEventListener("input",()=>{
        if(!Object.hasOwn(draft.values,parameter.name) || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
        draft.values[parameter.name]=valueInput.value; pendingBodyStarts();
      });
      row.append(toggleLabel,valueLabel);
      fieldset.append(row);
      bodyStartsFixedInputs.push({control:toggle,whenDisabled:()=>false},
        {control:valueInput,whenDisabled:()=>!Object.hasOwn(draft.values,parameter.name)});
    });
    const evidenceLabel=document.createElement("label"), evidenceInput=document.createElement("input"), evidenceText=document.createElement("span");
    evidenceInput.type="text"; evidenceInput.id=`bodyFixed-evidence-${frame.frame_index}`; evidenceLabel.htmlFor=evidenceInput.id;
    evidenceInput.value=draft.evidence;
    evidenceText.textContent=`Evidence for fixed pose on Frame ${frame.frame_index+1} `;
    evidenceLabel.append(evidenceText,evidenceInput);
    evidenceInput.addEventListener("input",()=>{
      if(!Object.keys(draft.values).length || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
      draft.evidence=evidenceInput.value; pendingBodyStarts();
    });
    const release=document.createElement("button");
    release.type="button"; release.id=`bodyFixed-release-${frame.frame_index}`;
    release.textContent=`Release all fixed controls on Frame ${frame.frame_index+1}`;
    release.onclick=()=>{
      if(!Object.keys(draft.values).length || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
      draft.values={}; pendingBodyStarts(); renderBodyStarts();
    };
    fieldset.append(evidenceLabel,release);
    container.append(fieldset);
    bodyStartsFixedInputs.push(
      {control:evidenceInput,whenDisabled:()=>!Object.keys(draft.values).length},
      {control:release,whenDisabled:()=>!Object.keys(draft.values).length});
  }
}
function renderBodyStarts() {
  const list=$("bodyStartsSelect"), fields=$("bodyStartsFields");
  list.replaceChildren(); fields.replaceChildren(); bodyStartsInputs=[];
  renderBodyStartsFixedPoses();
  bodyStartsSelected=Math.min(bodyStartsSelected,Math.max(0,bodyStartsDraft.length-1));
  for(let i=0;i<bodyStartsDraft.length;i++) {
    const option=document.createElement("option"); option.value=String(i); option.textContent="Start "+(i+1); list.append(option);
  }
  list.value=String(bodyStartsSelected);
  const start=bodyStartsDraft[bodyStartsSelected];
  if(!start) {controls();return;}
  const group=(title,parameters,values,prefix,fixedPose)=>{
    const fieldset=document.createElement("fieldset"), legend=document.createElement("legend");
    legend.textContent=title; fieldset.append(legend);
    parameters.forEach((parameter,index)=>{
      const label=document.createElement("label"), input=document.createElement("input"), text=document.createElement("span");
      input.type="number"; input.step="any"; input.min=String(parameter.lower); input.max=String(parameter.upper);
      input.id=`bodyStart-${prefix}-${index}`; label.htmlFor=input.id;
      input.value=Object.is(values[index],-0)?"-0":String(values[index]);
      input.readOnly=Object.hasOwn(fixedPose?.values ?? {},parameter.name);
      text.textContent=input.readOnly
        ? `${parameter.name} (${parameter.unit}); fixed for this frame. ${fixedPose.evidence?.trim() || "Supply fixed-pose evidence above."} `
        : `${parameter.name} (${parameter.unit}); ${parameter.lower} < value < ${parameter.upper} `;
      input.addEventListener("input",()=>{
        if(input.readOnly || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
        values[index]=input.value; pendingBodyStarts();
      });
      label.append(text,input); fieldset.append(label); bodyStartsInputs.push(input);
    });
    fields.append(fieldset);
  };
  group("Shared shape — same across every frame",bodyStartsView.shape,start.shape,"shape");
  for(const frame of bodyStartsView.frames) {
    group(frame.label,bodyStartsView.pose,start.poses.find(pose=>pose.frame_index===frame.frame_index).values,"pose-"+frame.frame_index,bodyStartsFixedDraft[frame.frame_index] ?? frame.fixed_pose);
  }
  controls();
}
function checkedBodyStartsView(text,input,edits) {
  const view=JSON.parse(text), hash=value=>typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
  const parsedEdits=edits?JSON.parse(edits):null, hasFixedEdits=Array.isArray(parsedEdits?.fixed_poses);
  if(view.schema!=="ftx-body-starts-review/1" || typeof view.input!=="string" || new Blob([view.input]).size>16*1024*1024 ||
      !hash(view.input_sha256) || !hash(view.original_input_sha256) || !hash(view.model_sha256) ||
      !Array.isArray(view.shape) || !Array.isArray(view.pose) || !Array.isArray(view.frames) ||
      !view.frames.length || view.frames.length>8 || !Array.isArray(view.starts) || view.starts.length>4 ||
      (!edits && (view.input!==input || view.input_sha256!==view.original_input_sha256)) ||
      (edits && ((!hasFixedEdits && !view.starts.length) || view.original_input_sha256!==bodyStartsView?.input_sha256 || view.model_sha256!==bodyStartsView?.model_sha256))) {
    throw Error("The engine did not return a source-bound initialization editor.");
  }
  for(const parameters of [view.shape,view.pose]) {
    if(parameters.length>128 || parameters.some(p=>typeof p.name!=="string" || typeof p.unit!=="string" ||
        !Number.isFinite(p.lower) || !Number.isFinite(p.upper) || p.lower>=p.upper)) {
      throw Error("The engine returned invalid initialization controls.");
    }
  }
  for(const [index,frame] of view.frames.entries()) {
    if(frame.frame_index!==index || typeof frame.label!=="string" || typeof frame.identity?.stream!=="string" ||
        typeof frame.identity.timestamp_us!=="string" || !/^(0|[1-9]\d*)$/.test(frame.identity.timestamp_us)) {
      throw Error("The engine returned invalid original frame identities.");
    }
    if(Object.hasOwn(frame,"fixed_pose") && !checkedFixedPose(frame.fixed_pose,view.pose)) {
      throw Error("The engine returned invalid fixed pose controls.");
    }
  }
  const validVector=(values,parameters)=>Array.isArray(values) && values.length===parameters.length &&
    values.every((value,i)=>Number.isFinite(value) && value>parameters[i].lower && value<parameters[i].upper);
  for(const start of view.starts) {
    if(!validVector(start.shape,view.shape) || !Array.isArray(start.poses) || start.poses.length!==view.frames.length ||
        new Set(start.poses.map(p=>p.frame_index)).size!==view.frames.length ||
        start.poses.some(p=>!Number.isSafeInteger(p.frame_index) || p.frame_index<0 || p.frame_index>=view.frames.length || !validVector(p.values,view.pose))) {
      throw Error("The engine returned incomplete initialization values.");
    }
    for(const pose of start.poses) {
      const fixed=view.frames[pose.frame_index].fixed_pose?.values ?? {};
      if(view.pose.some((parameter,index)=>Object.hasOwn(fixed,parameter.name) && pose.values[index]!==fixed[parameter.name])) {
        throw Error("The engine returned a start that disagrees with its fixed pose controls.");
      }
    }
  }
  if(edits) {
    if(JSON.stringify(view.shape)!==JSON.stringify(bodyStartsView.shape) ||
        JSON.stringify(view.pose)!==JSON.stringify(bodyStartsView.pose)) {
      throw Error("Initialization editing changed the original controls or frames.");
    }
    if(!hasFixedEdits) {
      if(JSON.stringify(view.frames)!==JSON.stringify(bodyStartsView.frames)) {
        throw Error("Initialization editing changed the original controls or frames.");
      }
    } else {
      if(view.frames.length!==bodyStartsView.frames.length || view.frames.some((frame,index)=>{
        const orig=bodyStartsView.frames[index], expectedEntry=parsedEdits.fixed_poses.find(item=>item.frame_index===index);
        if(!expectedEntry || frame.frame_index!==orig.frame_index || frame.label!==orig.label ||
            JSON.stringify(frame.identity)!==JSON.stringify(orig.identity)) return true;
        const expected=expectedEntry.fixed_pose ?? null;
        if(expected===null) return Object.hasOwn(frame,"fixed_pose");
        if(!Object.hasOwn(frame,"fixed_pose") || frame.fixed_pose.evidence!==expected.evidence) return true;
        const actualKeys=Object.keys(frame.fixed_pose.values).sort(), expectedKeys=Object.keys(expected.values).sort();
        return actualKeys.length!==expectedKeys.length || actualKeys.some((key,i)=>key!==expectedKeys[i] || frame.fixed_pose.values[key]!==expected.values[key]);
      })) {
        throw Error("Initialization editing changed the original controls or frames.");
      }
    }
  }
  return view;
}
function bodyStartsEdits() {
  const fixedChanged=bodyStartsFixedChanged();
  const minStarts=fixedChanged?0:1;
  if(bodyStartsDraft.length<minStarts || bodyStartsDraft.length>4) {
    throw Error(fixedChanged?"Supply 0–4 complete starts when updating fixed pose constraints; fitting still needs at least two.":"Supply 1–4 complete starts; fitting needs at least two.");
  }
  const jsonNum=value=>Object.is(value,-0)?"-0.0":JSON.stringify(value);
  const effectiveFixed=bodyStartsView.frames.map(frame=>{
    if(!fixedChanged) return frame.fixed_pose ?? null;
    const draft=bodyStartsFixedDraft[frame.frame_index], names=Object.keys(draft.values).sort();
    if(!names.length) return null;
    const values={};
    for(const name of names) {
      const parameter=bodyStartsView.pose.find(p=>p.name===name);
      const value=parameter?validFixedNumber(draft.values[name],parameter):null;
      if(value===null) {
        throw Error(`Enter a finite fixed ${name} for Frame ${frame.frame_index+1} strictly between ${parameter.lower} and ${parameter.upper}.`);
      }
      values[name]=value;
    }
    if(!draft.evidence.trim() || new Blob([draft.evidence]).size>4096) {
      throw Error(`Supply explicit fixed-pose evidence for Frame ${frame.frame_index+1} (at most 4096 UTF-8 bytes).`);
    }
    return {values,evidence:draft.evidence};
  });
  const vector=(values,parameters,fixedPose,startIndex,frameIndex)=>"["+values.map((raw,i)=>{
    const value=Number(raw), parameter=parameters[i];
    if(typeof raw==="string" && !raw.trim() || !Number.isFinite(value) || value<=parameter.lower || value>=parameter.upper) {
      throw Error(`Enter a finite ${parameter.name} strictly between ${parameter.lower} and ${parameter.upper}.`);
    }
    if(Object.hasOwn(fixedPose?.values ?? {},parameter.name) && value!==fixedPose.values[parameter.name]) {
      throw Error(fixedChanged
        ? `Start ${startIndex+1} Frame ${frameIndex+1} ${parameter.name} disagrees with its fixed pose value (${fixedPose.values[parameter.name]}); reconcile all starts explicitly before applying.`
        : `${parameter.name} is fixed for this frame; retain the original declared value.`);
    }
    // These tokens contain only validated numbers; source JSON and full-width identities stay native.
    return jsonNum(value);
  }).join(",")+"]";
  const fixedJson=fixedChanged?',"fixed_poses":['+bodyStartsView.frames.map(frame=>{
    const fixed=effectiveFixed[frame.frame_index];
    if(!fixed) return '{"frame_index":'+frame.frame_index+',"fixed_pose":null}';
    const entries=Object.keys(fixed.values).sort().map(name=>JSON.stringify(name)+":"+jsonNum(fixed.values[name])).join(",");
    return '{"frame_index":'+frame.frame_index+',"fixed_pose":{"values":{'+entries+'},"evidence":'+JSON.stringify(fixed.evidence)+'}}';
  }).join(",")+"]":"";
  return '{"input_sha256":'+JSON.stringify(bodyStartsView.input_sha256)+',"model_sha256":'+JSON.stringify(bodyStartsView.model_sha256)+',"starts":['+
    bodyStartsDraft.map((start,startIndex)=>'{"shape":'+vector(start.shape,bodyStartsView.shape,null,startIndex,-1)+',"poses":['+
    start.poses.map(pose=>'{"frame_index":'+pose.frame_index+',"values":'+vector(pose.values,bodyStartsView.pose,effectiveFixed[pose.frame_index],startIndex,pose.frame_index)+'}').join(",")+"]}").join(",")+"]"+fixedJson+"}";
}
async function runBodyStarts(apply=false) {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending || (!apply && (bodyStartsView || bodyStartsPending)) ||
      (apply && (!bodyStartsView || !bodyStartsPending))) return;
  const inputFile=bodyInputFile(), modelFile=$("bodyFitModel").files[0];
  stopBodyStarts(); const id=bodyStartsTicket;
  $("bodyStartsError").textContent="";
  const fail=error=>{
    if(id!==bodyStartsTicket) return;
    stopBodyStarts(); $("bodyStartsError").textContent=String(error.message || error);
    $("bodyStartsStatus").textContent="Starting values or fixed pose constraints were not applied. Correct them or cancel pending edits."; controls();
  };
  try {
    if(!inputFile || inputFile.size>16*1024*1024 || !modelFile || modelFile.size===0 || modelFile.size>512*1024*1024 ||
        (apply && (inputFile!==bodyStartsSource.inputFile || modelFile!==bodyStartsSource.modelFile))) {
      throw Error("Choose the prepared input up to 16 MiB and its exact converted model up to 512 MiB.");
    }
    const edits=apply?bodyStartsEdits():"";
    bodyStartsBusy=true; controls(); $("bodyStartsStatus").textContent="Reading the source and checking declared starting values…";
    const input=apply?bodyStartsView.input:await bodyInputText(inputFile);
    if(id!==bodyStartsTicket) return;
    const model=await modelFile.arrayBuffer();
    if(id!==bodyStartsTicket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyStartsWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyStartsWorker || m.request!==bodyStartsTicket) return;
      if(m.type==="progress") {$("bodyStartsStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      try {
        const view=checkedBodyStartsView(m.report,input,edits);
        if(apply) withdrawBodyFit();
        withdrawBodyTargets(); withdrawBodyPoints(); keepBodyInput(view,input,inputFile,modelFile);
        stopBodyStarts();
        bodyStartsSource ??= {input,inputFile,modelFile,input_sha256:view.original_input_sha256};
        bodyStartsView=view; bodyStartsDraft=copyBodyStarts(view.starts); bodyStartsFixedDraft=copyBodyFixedPoses(view.frames); bodyStartsPending=false;
        renderBodyStarts(); bodyStartsDownload();
        $("bodyStartsStatus").textContent=`${apply?"Applied":"Loaded"} ${view.starts.length} checked starts. `+
          (view.starts.length===0?"Add an explicitly authored start to preview it.":view.starts.length===1?"Preview this start; add a distinct second start before fitting.":"Preview the declared poses or fit from these exact values.");
        if(apply) $("bodyFitStatus").textContent="Checked starting values and pose constraints applied. Preview them or run the fit again.";
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyStartsWorker)fail(error);};
    current.postMessage({request:id,op:"body-fit-starts",model,input,edits},[model]);
  } catch(error) {fail(error);}
}
function copyBodyPoints(frames) {
  return frames.map(frame=>({frame_index:frame.frame_index,keypoints:frame.keypoints.map(p=>({...p,pixel_px:[...p.pixel_px]})),
    silhouette:frame.silhouette?{evidence:frame.silhouette.evidence,lines:frame.silhouette.lines.map(line=>({...line,
      intervals_text:line.intervals_px.map(pair=>pair.join(", ")).join("\n"),background:line.intervals_px.length===0}))}:null,
    silhouette_changed:false,silhouette_selected:0}));
}
function stopBodyPoints() {
  ++bodyPointsTicket; bodyPointsWorker?.terminate(); bodyPointsWorker=null; bodyPointsBusy=false;
}
function withdrawBodyPointsImage(clearFile=true) {
  stopBodySilhouetteDrawing();
  ++bodyPointsImageTicket; bodyPointsImageWorker?.terminate(); bodyPointsImageWorker=null; bodyPointsImageBusy=false;
  bodyPointsBitmap?.close(); bodyPointsBitmap=null; $("bodyPointsCanvas").hidden=true;
  if(clearFile) $("bodyPointsImage").value="";
  $("bodyPointsImageStatus").textContent="Choose the original photograph and verify it before placing observations on the image.";
  controls();
}
function withdrawBodyPoints() {
  stopBodyPoints(); withdrawBodyPointsImage(); revoke(bodyPointsUrls); $("bodyPointsDownloads").replaceChildren();
  bodyPointsSource=null; bodyPointsView=null; bodyPointsDraft=[]; bodyPointsPending=false; bodyPointsSelected=0;
  bodyPointsReviewText=null; clearBodyMask();
  for(const id of ["bodyPointsFrame","bodyPointsTarget","bodyPointsRows"]) $(id).replaceChildren();
  $("bodyPointsError").textContent=""; $("bodyPointsStatus").textContent="Open the current prepared input to observe its declared targets.";
  controls();
}
function bodyPointsDownload() {
  revoke(bodyPointsUrls); $("bodyPointsDownloads").replaceChildren();
  if(bodyPointsView && !bodyPointsPending && !bodyPointsBusy) {
    link($("bodyPointsDownloads"),bodyPointsView.input,"body-fit-input-observations.json","application/json",bodyPointsUrls);
    if(bodyPointsView.mask_import && bodyPointsReviewText) link($("bodyPointsDownloads"),bodyPointsReviewText,"body-mask-import.json","application/json",bodyPointsUrls);
  }
}
function pendingBodyPoints() {
  withdrawBodyTargets();
  stopBodyPoints(); bodyPointsPending=true; bodyPointsDownload(); withdrawBodyFit();
  $("bodyPointsError").textContent="";
  $("bodyPointsStatus").textContent="Pending observations. Complete each point and silhouette slice, then apply all frames or cancel before previewing or fitting.";
  controls();
}
function drawBodyPoints() {
  const frame=bodyPointsView?.frames[bodyPointsSelected], canvas=$("bodyPointsCanvas");
  if(!frame || !bodyPointsBitmap) {canvas.hidden=true;return;}
  const [w,h]=frame.image_size_px, scale=Math.min(1,1100/w,700/h);
  canvas.width=Math.max(1,Math.round(w*scale)); canvas.height=Math.max(1,Math.round(h*scale));
  const c=canvas.getContext("2d"); c.drawImage(bodyPointsBitmap,0,0,canvas.width,canvas.height);
  const drawSlice=(line,intervals,selected)=>{
    const at=Number(line.at_px),horizontal=line.axis==="horizontal";
    if(!["horizontal","vertical"].includes(line.axis) || String(line.at_px).trim()==="" || !Number.isFinite(at)) return;
    if(at<0 || at>(horizontal?h:w)-1) return;
    const point=value=>horizontal?[(value+.5)*canvas.width/w,(at+.5)*canvas.height/h]:[(at+.5)*canvas.width/w,(value+.5)*canvas.height/h];
    if(selected || line.background) {
      const [a,b]=[0,(horizontal?w:h)-1].map(point);c.strokeStyle="#475569";c.lineWidth=1;c.setLineDash?.([5,5]);
      c.beginPath();c.moveTo(...a);c.lineTo(...b);c.stroke();c.setLineDash?.([]);
    }
    c.strokeStyle=selected?"#dc3030":line.partition==="held_out"?"#7c3aed":"#b45309";c.lineWidth=selected?4:2;
    for(const pair of intervals) {
      const [a,b]=pair.map(point);c.beginPath();c.moveTo(...a);c.lineTo(...b);c.stroke();
    }
  };
  const silhouette=bodyPointsDraft[bodyPointsSelected].silhouette;
  for(const [i,line] of (silhouette?.lines || []).entries()) {
    let intervals=[];try {intervals=bodySilhouetteIntervals(line,frame);} catch {}
    drawSlice(line,intervals,i===Number($("bodySilhouetteLine").value));
  }
  if(bodySilhouetteDrawing?.start!==null && bodySilhouetteDrawing) {
    const line=silhouette?.lines[bodySilhouetteDrawing.line];
    if(line) drawSlice(line,[[bodySilhouetteDrawing.start,bodySilhouetteDrawing.start+1]],true);
  }
  for(const p of bodyPointsDraft[bodyPointsSelected].keypoints) {
    if(p.pixel_px.some(v=>typeof v==="string" && !v.trim() || !Number.isFinite(Number(v)))) continue;
    const [x,y]=p.pixel_px.map(Number);
    if(x<0 || y<0 || x>w-1 || y>h-1) continue;
    const px=(x+.5)*canvas.width/w, py=(y+.5)*canvas.height/h;
    c.strokeStyle=p.name===$("bodyPointsTarget").value?"#dc3030":"#b45309"; c.lineWidth=2;
    c.beginPath(); c.arc(px,py,5,0,2*Math.PI); c.stroke(); c.fillStyle="#111"; c.font="12px system-ui";
    c.fillText(p.name+" ("+(p.partition==="held_out"?"CHECK":p.partition==="fit"?"FIT":"choose role")+")",px+7,py-7);
  }
  canvas.hidden=false;
}
function renderBodyPointForm() {
  const name=$("bodyPointsTarget").value, frame=bodyPointsView?.frames[bodyPointsSelected];
  const point=bodyPointsDraft[bodyPointsSelected]?.keypoints.find(p=>p.name===name), original=frame?.keypoints.find(p=>p.name===name);
  const number=value=>Object.is(value,-0)?"-0":String(value ?? "");
  $("bodyPointsX").value=number(point?.pixel_px[0]); $("bodyPointsY").value=number(point?.pixel_px[1]);
  $("bodyPointsSigma").value=number(point?.sigma_px ?? original?.sigma_px);
  $("bodyPointsPartition").value=point?.partition ?? original?.partition ?? "";
  const target=bodyPointsView?.targets.find(t=>t.name===name);
  $("bodyPointsDefinition").textContent=target?"Declared model target: "+JSON.stringify(target.definition):"Choose a declared target. No anatomy is inferred from the image.";
  renderBodyPointRows(); controls();
}
function renderBodyPointRows() {
  $("bodyPointsRows").replaceChildren();
  for(const point of bodyPointsDraft[bodyPointsSelected]?.keypoints || []) {
    const row=document.createElement("tr");
    for(const value of [point.name,point.partition==="held_out"?"CHECK":point.partition || "Choose role",...point.pixel_px,point.sigma_px]) {
      const cell=document.createElement("td"); cell.textContent=value===""?"Required":String(value); row.append(cell);
    }
    $("bodyPointsRows").append(row);
  }
  drawBodyPoints();
}
function renderBodyPoints() {
  const selected=$("bodyPointsTarget").value;
  $("bodyPointsFrame").replaceChildren(); $("bodyPointsTarget").replaceChildren();
  const option=(parent,value,label)=>{const o=document.createElement("option");o.value=String(value);o.textContent=label;parent.append(o);};
  option($("bodyPointsTarget"),"","Choose a declared target");
  for(const target of bodyPointsView?.targets || []) option($("bodyPointsTarget"),target.name,target.name);
  for(const frame of bodyPointsView?.frames || []) option($("bodyPointsFrame"),frame.frame_index,frame.label);
  $("bodyPointsFrame").value=String(bodyPointsSelected);
  $("bodyPointsTarget").value=bodyPointsView?.targets.some(t=>t.name===selected)?selected:"";
  const frame=bodyPointsView?.frames[bodyPointsSelected];
  $("bodyPointsImageSource").textContent=frame?.image_review?"Capture photograph: "+frame.image_name+". "+
    (capturedBodyImage(frame.image_name)?"The matching capture image is ready to verify here. ":"")+
    "Stored pixels are already oriented ("+frame.rotation_cw_deg+"° recorded).":
    "This frame has no original-image binding. Enter independently reviewed coordinates in its stored pixel space.";
  renderBodyPointForm();
  renderBodySilhouette();
}
function editBodyPoint() {
  if(!bodyPointsView || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  const name=$("bodyPointsTarget").value;
  if(!bodyPointsView.targets.some(t=>t.name===name)) return;
  const points=bodyPointsDraft[bodyPointsSelected].keypoints;
  let point=points.find(p=>p.name===name);
  if(!point) {point={name};points.push(point);}
  const original=bodyPointsView.frames[bodyPointsSelected].keypoints.find(p=>p.name===name);
  Object.assign(point,{pixel_px:[$("bodyPointsX").value,$("bodyPointsY").value],
    sigma_px:original?.sigma_px ?? $("bodyPointsSigma").value,partition:original?.partition ?? $("bodyPointsPartition").value});
  pendingBodyPoints(); renderBodyPointRows(); controls();
}
function stopBodySilhouetteDrawing() {
  bodySilhouetteDrawing=null;$("bodySilhouettePickStatus").textContent="";
}
function originalBodySilhouetteSlice(line,frame) {
  if(!line || String(line.at_px).trim()==="" || !Number.isFinite(Number(line.at_px))) return;
  return frame?.silhouette?.lines.find(old=>old.axis===line.axis && old.at_px===Number(line.at_px));
}
function bodySilhouetteNumber(raw,lo,hi,label) {
  const value=Number(raw);
  if(typeof raw==="string" && !raw.trim() || !Number.isFinite(value) || value<lo || value>hi) throw Error("Enter a finite "+label+" in "+lo+".."+hi+".");
  return value;
}
function bodySilhouetteIntervals(line,frame) {
  if(!["horizontal","vertical"].includes(line.axis)) throw Error("Choose a silhouette slice axis.");
  if(line.background) return [];
  const text=line.intervals_text.trim(),max=frame.image_size_px[line.axis==="horizontal"?0:1]-1;
  if(!text) throw Error("Enter foreground interval pairs, or explicitly mark the slice as background.");
  const rows=text.split(/\r?\n/);
  if(rows.length>8) throw Error("A silhouette slice permits at most eight foreground intervals.");
  const intervals=rows.map(row=>{
    const pair=row.split(",");
    if(pair.length!==2) throw Error("Enter one low, high pixel pair per silhouette interval line.");
    const values=pair.map(value=>bodySilhouetteNumber(value,0,max,"silhouette interval endpoint"));
    if(values[0]>=values[1]) throw Error("Every silhouette interval needs a lower endpoint strictly before its upper endpoint.");
    return values;
  });
  if(intervals.some((pair,i)=>i>0 && pair[0]<=intervals[i-1][1])) throw Error("Silhouette intervals must be ordered and disjoint, without touching or overlapping.");
  return intervals;
}
function bodySilhouetteValue(silhouette,frame,manual=true) {
  if(!silhouette) return null;
  if(typeof silhouette.evidence!=="string" || !silhouette.evidence.trim() || new Blob([silhouette.evidence]).size>4096 ||
      manual && silhouette.evidence.includes("decoded_mask_sha256:")) throw Error("Declare manual clothing, occlusion and sampling evidence (1..4096 bytes), without an imported-mask source marker.");
  if(!silhouette.lines.length || silhouette.lines.length>64) throw Error("A silhouette needs one to 64 distinct slices.");
  const lines=silhouette.lines.map(line=>{
    if(!["horizontal","vertical"].includes(line.axis)) throw Error("Choose a silhouette slice axis.");
    if(!["fit","held_out"].includes(line.partition)) throw Error("Choose FIT or CHECK explicitly for every silhouette slice.");
    return {axis:line.axis,at_px:bodySilhouetteNumber(line.at_px,0,frame.image_size_px[line.axis==="horizontal"?1:0]-1,"silhouette fixed coordinate"),
      intervals_px:bodySilhouetteIntervals(line,frame),sigma_px:bodySilhouetteNumber(line.sigma_px,1e-6,1e6,"silhouette sigma"),partition:line.partition};
  });
  if(new Set(lines.map(line=>line.axis+":"+line.at_px)).size!==lines.length) throw Error("Silhouette slices must have distinct axis and fixed-coordinate pairs.");
  if(!lines.some(line=>line.intervals_px.length)) throw Error("A silhouette needs foreground on at least one slice.");
  for(const line of lines) {
    const original=frame.silhouette?.lines.find(old=>old.axis===line.axis && old.at_px===line.at_px);
    if(original && (original.partition!==line.partition || original.sigma_px!==line.sigma_px)) throw Error("Existing silhouette uncertainty and FIT/CHECK roles stay fixed.");
  }
  return {evidence:silhouette.evidence,lines};
}
function bodySilhouetteIdentity(value) {
  return JSON.stringify(value?[value.evidence,value.lines.map(line=>[line.axis,line.at_px,line.intervals_px,line.sigma_px,line.partition])]:null);
}
function renderBodySilhouette() {
  const frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected],select=$("bodySilhouetteLine");
  select.replaceChildren();
  for(const [i,line] of (frame?.silhouette?.lines || []).entries()) {
    const option=document.createElement("option");option.value=String(i);
    option.textContent="Slice "+(i+1)+": "+(line.axis || "choose axis")+" at "+(String(line.at_px).trim() || "?")+" px ("+(line.partition==="held_out"?"CHECK":line.partition || "choose role")+")";select.append(option);
  }
  const selected=frame?.silhouette_selected ?? 0;select.value=frame?.silhouette?.lines[selected]?String(selected):"";
  const line=frame?.silhouette?.lines[selected];
  for(const [id,value] of [["bodySilhouetteAxis",line?.axis],["bodySilhouetteAt",line?.at_px],["bodySilhouetteSigma",line?.sigma_px],
    ["bodySilhouettePartition",line?.partition],["bodySilhouetteIntervals",line?.intervals_text],["bodySilhouetteEvidence",frame?.silhouette?.evidence]]) $(id).value=String(value ?? "");
  $("bodySilhouetteBackground").checked=line?.background ?? false;
  $("bodySilhouetteAvailability").textContent=source?.silhouette_reason ?? "Open observations to review this frame's silhouette availability.";
  controls();drawBodyPoints();
}
function editBodySilhouette() {
  const frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected];
  if(!frame || source?.silhouette_editable!==true || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  const line=frame.silhouette?.lines[frame.silhouette_selected];if(!line)return;
  const original=originalBodySilhouetteSlice(line,source);
  if(!original) Object.assign(line,{axis:$("bodySilhouetteAxis").value,at_px:$("bodySilhouetteAt").value,
    sigma_px:$("bodySilhouetteSigma").value,partition:$("bodySilhouettePartition").value});
  Object.assign(line,{intervals_text:$("bodySilhouetteIntervals").value,background:$("bodySilhouetteBackground").checked});
  const fixed=originalBodySilhouetteSlice(line,source);
  if(fixed) {
    line.sigma_px=fixed.sigma_px;line.partition=fixed.partition;
    $("bodySilhouetteSigma").value=String(fixed.sigma_px);$("bodySilhouettePartition").value=fixed.partition;
  }
  frame.silhouette.evidence=$("bodySilhouetteEvidence").value;frame.silhouette_changed=true;
  stopBodySilhouetteDrawing();pendingBodyPoints();controls();drawBodyPoints();
}
function pickBodySilhouette(x,y) {
  const drawing=bodySilhouetteDrawing,frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected];
  if(!drawing || drawing.frame!==bodyPointsSelected || source?.silhouette_editable!==true) return;
  const line=frame.silhouette?.lines[drawing.line];if(!line)return;
  const value=line.axis==="horizontal"?x:y;
  if(drawing.start===null) {
    drawing.start=value;$("bodySilhouettePickStatus").textContent="First endpoint: "+value+" px. Click the higher endpoint along the declared slice.";drawBodyPoints();return;
  }
  if(value<=drawing.start) throw Error("Pick the higher endpoint after the first; intervals are never reordered or clamped.");
  const previous=line.intervals_text;
  line.intervals_text=(previous.trim()?previous.trim()+"\n":"")+drawing.start+", "+value;
  try {bodySilhouetteIntervals(line,source);} catch(error) {line.intervals_text=previous;throw error;}
  frame.silhouette_changed=true;stopBodySilhouetteDrawing();pendingBodyPoints();renderBodySilhouette();
  $("bodySilhouettePickStatus").textContent="Interval added in stored pixels. Review every slice, then apply all observations.";
}
function bodyPointsEdits() {
  if(bodySilhouetteDrawing) throw Error("Finish or cancel silhouette interval picking before applying observations.");
  const number=(raw,lo,hi,label)=>{
    const value=Number(raw);
    if(typeof raw==="string" && !raw.trim() || !Number.isFinite(value) || value<lo || value>hi) throw Error("Enter a finite "+label+" in "+lo+".."+hi+".");
    return Object.is(value,-0)?"-0.0":JSON.stringify(value);
  };
  const frames=bodyPointsDraft.map((frame,i)=>{
    const source=bodyPointsView.frames[i];let silhouette="";
    if(frame.silhouette_changed) {
      if(source.silhouette_editable!==true) throw Error("This frame's imported mask or camera makes its silhouette read-only.");
      const value=bodySilhouetteValue(frame.silhouette,source);
      silhouette=',"silhouette_edit":'+JSON.stringify(value?{action:"replace",silhouette:value}:{action:"remove"});
    }
    return '{"frame_index":'+frame.frame_index+',"keypoints":['+frame.keypoints.map(p=>{
    if(!["fit","held_out"].includes(p.partition)) throw Error("Choose FIT or CHECK explicitly for "+p.name+".");
    const [w,h]=bodyPointsView.frames[i].image_size_px;
    return '{"name":'+JSON.stringify(p.name)+',"partition":'+JSON.stringify(p.partition)+',"sigma_px":'+number(p.sigma_px,1e-6,1e6,"sigma")+
      ',"pixel_px":['+number(p.pixel_px[0],0,w-1,"x pixel")+','+number(p.pixel_px[1],0,h-1,"y pixel")+']}';
    }).join(",")+']'+silhouette+'}';
  });
  return '{"input_sha256":'+JSON.stringify(bodyPointsView.input_sha256)+',"model_sha256":'+JSON.stringify(bodyPointsView.model_sha256)+',"frames":['+frames.join(",")+']}';
}
function checkedBodyPointsView(text,input,apply,mask=null) {
  const v=JSON.parse(text), hash=value=>typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
  if(v.schema!=="ftx-body-observations-review/1" || v.status!=="OBSERVATION_REVIEW" || v.body_fitted!==false ||
      typeof v.input!=="string" || new Blob([v.input]).size>16*1024*1024 || !hash(v.input_sha256) || !hash(v.original_input_sha256) || !hash(v.model_sha256) ||
      !Array.isArray(v.targets) || v.targets.length>128 || new Set(v.targets.map(t=>t.name)).size!==v.targets.length ||
      v.targets.some(t=>typeof t.name!=="string" || !t.name.trim() || t.name.length>256 || !t.definition) ||
      !Array.isArray(v.frames) || v.frames.length<2 || v.frames.length>8 || !Number.isSafeInteger(v.start_count) || v.start_count<0 || v.start_count>4 ||
      (!apply && (v.input!==input || v.input_sha256!==v.original_input_sha256)) ||
      (apply && (v.original_input_sha256!==bodyPointsView.input_sha256 || v.model_sha256!==bodyPointsView.model_sha256))) {
    throw Error("The engine did not return a source-bound observation draft.");
  }
  for(const [i,frame] of v.frames.entries()) {
    if(frame.frame_index!==i || typeof frame.label!=="string" || !Array.isArray(frame.image_size_px) || frame.image_size_px.length!==2 ||
        frame.image_size_px.some(n=>!Number.isSafeInteger(n) || n<2 || n>1000000) || ![0,90,180,270].includes(frame.rotation_cw_deg) ||
        !(frame.image_review===null || typeof frame.image_review==="string" && frame.image_review.length<=65536 && typeof frame.image_name==="string") ||
        typeof frame.silhouette_editable!=="boolean" || typeof frame.silhouette_reason!=="string" || frame.silhouette_reason.length>4096 ||
        !(frame.silhouette===null || frame.silhouette && typeof frame.silhouette==="object" && Array.isArray(frame.silhouette.lines)) ||
        !Array.isArray(frame.keypoints) || frame.keypoints.length>128 || new Set(frame.keypoints.map(p=>p.name)).size!==frame.keypoints.length ||
        frame.keypoints.some(p=>!v.targets.some(t=>t.name===p.name) || !["fit","held_out"].includes(p.partition) || !Number.isFinite(p.sigma_px) || p.sigma_px<1e-6 || p.sigma_px>1e6 ||
          !Array.isArray(p.pixel_px) || p.pixel_px.length!==2 || p.pixel_px.some((x,j)=>!Number.isFinite(x) || x<0 || x>frame.image_size_px[j]-1))) {
      throw Error("The engine returned invalid observation controls or frame coordinates.");
    }
    bodySilhouetteValue(copyBodyPoints([frame])[0].silhouette,frame,false);
    if(apply) {
      if(mask && i===mask.frame_index) {
        const receipt=v.mask_import, source=bodyPointsView.frames[i];
        if(!receipt || receipt.schema!=="ftx-body-mask-import/1" || receipt.frame_index!==i ||
            receipt.source_input_sha256!==bodyPointsView.input_sha256 || receipt.input_sha256!==v.input_sha256 ||
            receipt.model_sha256!==v.model_sha256 || receipt.mask_name!==mask.mask_name || receipt.evidence!==mask.evidence ||
            !Array.isArray(receipt.samples) || JSON.stringify(receipt.samples.map(s=>[s.axis,s.index,s.sigma_px,s.partition]))!==JSON.stringify(mask.samples.map(s=>[s.axis,s.index,s.sigma_px,s.partition])) ||
            JSON.stringify(receipt.image_size_px)!==JSON.stringify(source.image_size_px) || receipt.rotation_cw_deg!==source.rotation_cw_deg ||
            !hash(receipt.encoded_mask_sha256) || !hash(receipt.decoded_mask_sha256) || source.silhouette ||
            !frame.silhouette || frame.silhouette_editable!==false ||
            frame.silhouette.evidence!==mask.evidence+"; encoded_mask_sha256:"+receipt.encoded_mask_sha256+"; decoded_mask_sha256:"+receipt.decoded_mask_sha256) {
          throw Error("The engine did not retain the selected mask, source bindings and sampling evidence.");
        }
        const requested=mask.samples.map(s=>JSON.stringify([s.axis,s.index,s.sigma_px,s.partition])).sort();
        const sampled=frame.silhouette.lines.map(s=>JSON.stringify([s.axis,s.at_px,s.sigma_px,s.partition])).sort();
        if(JSON.stringify(requested)!==JSON.stringify(sampled)) throw Error("Mask import changed the declared slice positions, uncertainty or FIT/CHECK roles.");
      } else {
        const draft=bodyPointsDraft[i],expected=draft.silhouette_changed?bodySilhouetteValue(draft.silhouette,bodyPointsView.frames[i]):bodyPointsView.frames[i].silhouette;
        if(bodySilhouetteIdentity(frame.silhouette)!==bodySilhouetteIdentity(expected)) throw Error("The engine did not retain the requested silhouette observations.");
      }
      if(mask && JSON.stringify(frame.keypoints)!==JSON.stringify(bodyPointsView.frames[i].keypoints)) throw Error("Mask import changed existing landmark observations.");
    }
  }
  const evidence=view=>JSON.stringify([view.targets,view.start_count,view.frames.map(({keypoints,silhouette,...frame})=>{
    if(mask && frame.frame_index===mask.frame_index) {
      const {silhouette_editable,silhouette_reason,...source}=frame;return source;
    }
    return frame;
  })]);
  if(apply && evidence(v)!==evidence(bodyPointsView)) throw Error("Observation editing changed the original targets, starts or image bindings.");
  return v;
}
async function runBodyPoints(apply=false) {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || (!apply && (bodyPointsView || bodyPointsPending)) ||
      (apply && (!bodyPointsView || !bodyPointsPending))) return;
  const inputFile=bodyInputFile(), modelFile=$("bodyFitModel").files[0];
  stopBodyPoints(); const id=bodyPointsTicket; $("bodyPointsError").textContent="";
  const fail=error=>{if(id!==bodyPointsTicket)return;stopBodyPoints();$("bodyPointsError").textContent=String(error.message || error);
    $("bodyPointsStatus").textContent="Observations were not applied. Correct them or cancel pending edits.";controls();};
  try {
    if(!inputFile || inputFile.size>16*1024*1024 || !modelFile || !modelFile.size || modelFile.size>512*1024*1024 ||
        (apply && (inputFile!==bodyPointsSource.inputFile || modelFile!==bodyPointsSource.modelFile))) throw Error("Choose the prepared input up to 16 MiB and its exact model up to 512 MiB.");
    const edits=apply?bodyPointsEdits():"";
    bodyPointsBusy=true; controls(); $("bodyPointsStatus").textContent="Checking the exact model, cameras and declared observations…";
    const input=apply?bodyPointsView.input:await bodyInputText(inputFile);
    if(id!==bodyPointsTicket) return;
    const model=await modelFile.arrayBuffer();
    if(id!==bodyPointsTicket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyPointsWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyPointsWorker || m.request!==bodyPointsTicket) return;
      if(m.type==="progress") {$("bodyPointsStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      try {
        const view=checkedBodyPointsView(m.report,input,apply);
        if(apply) withdrawBodyFit();
        withdrawBodyTargets(); withdrawBodyStarts(); keepBodyInput(view,input,inputFile,modelFile); stopBodyPoints();
        bodyPointsSource ??= {inputFile,modelFile}; bodyPointsView=view; bodyPointsDraft=copyBodyPoints(view.frames); bodyPointsPending=false;
        bodyPointsReviewText=m.report;
        renderBodyPoints(); bodyPointsDownload();
        $("bodyPointsStatus").textContent=(apply?"Applied ":"Loaded ")+view.frames.reduce((n,f)=>n+f.keypoints.length,0)+" landmarks and "+
          view.frames.reduce((n,f)=>n+(f.silhouette?.lines.length ?? 0),0)+" silhouette slices. Continue with starting values, or preview and fit the current input.";
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyPointsWorker)fail(error);};
    current.postMessage({request:id,op:"body-fit-observations",model,input,edits},[model]);
  } catch(error) {fail(error);}
}
function clearBodyMask() {
  for(const id of ["bodyMaskFile","bodyMaskFitRows","bodyMaskCheckRows","bodyMaskFitColumns","bodyMaskCheckColumns","bodyMaskSigma","bodyMaskEvidence"]) $(id).value="";
}
function changeBodyMask() {
  if(bodyPointsBusy) {
    stopBodyPoints();bodyPointsDownload();
    $("bodyPointsStatus").textContent="Mask import cancelled after its source or declarations changed; the last applied input is unchanged.";
  }
  controls();
}
function bodyMaskSelection(name) {
  const frame=bodyPointsView.frames[bodyPointsSelected], samples=[];
  const sigma=bodySilhouetteNumber($("bodyMaskSigma").value,1e-6,1e6,"mask contour sigma");
  const evidence=$("bodyMaskEvidence").value;
  if(!evidence.trim() || new Blob([evidence]).size>3000 ||
      evidence.includes("decoded_mask_sha256:") || evidence.includes("encoded_mask_sha256:")) {
    throw Error("Declare segmentation, clothing and occlusion evidence (1..3000 bytes), without source-hash markers.");
  }
  for(const [id,axis,partition] of [["bodyMaskFitRows","horizontal","fit"],["bodyMaskCheckRows","horizontal","held_out"],
      ["bodyMaskFitColumns","vertical","fit"],["bodyMaskCheckColumns","vertical","held_out"]]) {
    const text=$(id).value.trim();if(!text)continue;
    for(const token of text.split(",")) {
      if(!/^(0|[1-9]\d*)$/.test(token.trim())) throw Error("Mask slice positions must be zero-based integers separated by commas.");
      const index=Number(token.trim()), limit=frame.image_size_px[axis==="horizontal"?1:0];
      if(!Number.isSafeInteger(index) || index>=limit) throw Error("A declared mask slice lies outside this frame.");
      samples.push({axis,index,sigma_px:sigma,partition});
    }
  }
  if(samples.length<1 || samples.length>64 || new Set(samples.map(s=>s.axis+":"+s.index)).size!==samples.length) {
    throw Error("Declare 1–64 distinct mask slices; a row or column cannot be both FIT and CHECK.");
  }
  return {input_sha256:bodyPointsView.input_sha256,model_sha256:bodyPointsView.model_sha256,
    frame_index:bodyPointsSelected,mask_name:name,evidence,samples};
}
async function runBodyMask() {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView || bodyPointsBusy || bodyPointsPending || bodyFitBusy ||
      bodyStartsBusy || bodyStartsPending || !bodyPointsView || bodyPointsView.frames[bodyPointsSelected].silhouette) return;
  const inputFile=bodyInputFile(),modelFile=$("bodyFitModel").files[0],maskFile=$("bodyMaskFile").files[0];
  stopBodyPoints();const id=bodyPointsTicket;$("bodyPointsError").textContent="";
  const fail=error=>{
    if(id!==bodyPointsTicket)return;
    stopBodyPoints();bodyPointsDownload();$("bodyPointsError").textContent=String(error.message || error);
    $("bodyPointsStatus").textContent="Mask not imported. The last applied input is unchanged; correct the mask or declarations and retry.";controls();
  };
  try {
    if(!inputFile || inputFile!==bodyPointsSource?.inputFile || !modelFile || modelFile!==bodyPointsSource?.modelFile ||
        !modelFile.size || modelFile.size>512*1024*1024 || !maskFile || !maskFile.size || maskFile.size>128*1024*1024) {
      throw Error("Use the opened input and exact model, and choose a binary PNG mask up to 128 MiB.");
    }
    const selection=bodyMaskSelection(maskFile.name),input=bodyPointsView.input;
    bodyPointsBusy=true;bodyPointsDownload();withdrawBodyFit();stopBodySilhouetteDrawing();controls();
    $("bodyPointsStatus").textContent="Reading the local mask and checking its exact source bindings…";
    const model=await modelFile.arrayBuffer();if(id!==bodyPointsTicket)return;
    const mask=await maskFile.arrayBuffer();if(id!==bodyPointsTicket)return;
    if(model.byteLength!==modelFile.size || mask.byteLength!==maskFile.size) throw Error("A selected source changed while it was being read.");
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"});bodyPointsWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyPointsWorker || m.request!==bodyPointsTicket)return;
      if(m.type==="progress") {$("bodyPointsStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      try {
        const view=checkedBodyPointsView(m.report,input,true,selection);
        withdrawBodyTargets();withdrawBodyStarts();keepBodyInput(view,input,inputFile,modelFile);stopBodyPoints();
        bodyPointsView=view;bodyPointsReviewText=m.report;bodyPointsDraft=copyBodyPoints(view.frames);bodyPointsPending=false;
        clearBodyMask();renderBodyPoints();bodyPointsDownload();
        $("bodyPointsStatus").textContent="Imported "+selection.samples.length+" source-bound silhouette slices into "+view.frames[selection.frame_index].label+
          ". Review the read-only samples over the photograph, then continue with starting values or fitting.";
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyPointsWorker)fail(error);};
    current.postMessage({request:id,op:"body-fit-mask",model,input,mask,selection:JSON.stringify(selection)},[model,mask]);
  } catch(error) {fail(error);}
}
async function runBodyPointsImage() {
  const frame=bodyPointsView?.frames[bodyPointsSelected];
  const file=$("bodyPointsImage").files[0] || capturedBodyImage(frame?.image_name);
  if(bodyPointsImageBusy || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || !frame?.image_review) return;
  withdrawBodyPointsImage(false); const id=bodyPointsImageTicket;
  const fail=error=>{if(id!==bodyPointsImageTicket)return;withdrawBodyPointsImage(false);
    $("bodyPointsImageStatus").textContent="Photograph refused: "+String(error.message || error);};
  try {
    if(!file || !file.size || file.size>128*1024*1024 || frame.image_size_px[0]*frame.image_size_px[1]>40000000) throw Error("Choose the matching PNG or JPEG up to 128 MiB and 40 million pixels.");
    bodyPointsImageBusy=true; controls(); $("bodyPointsImageStatus").textContent="Verifying the input-bound photograph…";
    const image=await file.arrayBuffer(); if(id!==bodyPointsImageTicket)return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyPointsImageWorker=current;
    current.onmessage=async({data:m})=>{
      if(current!==bodyPointsImageWorker || m.request!==bodyPointsImageTicket)return;
      if(m.type==="progress") {$("bodyPointsImageStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      current.terminate(); bodyPointsImageWorker=null;
      try {
        const receipt=JSON.parse(m.report);
        if(receipt.schema!=="ftx-body-frame-image/1" || receipt.review_kind!=="OBSERVATION_REVIEW" || receipt.orientation!=="already_applied_stored_pixels" ||
            !(m.preview instanceof Uint8Array) || !m.preview.byteLength) throw Error("The engine did not return verified observation pixels.");
        const bitmap=await createImageBitmap(new Blob([m.preview],{type:"image/png"}),{imageOrientation:"none"});
        if(id!==bodyPointsImageTicket) {bitmap.close();return;}
        if(bitmap.width!==frame.image_size_px[0] || bitmap.height!==frame.image_size_px[1]) {bitmap.close();throw Error("Photograph dimensions disagree with the stored frame.");}
        bodyPointsBitmap=bitmap; bodyPointsImageBusy=false; drawBodyPoints(); controls();
        $("bodyPointsImageStatus").textContent="Verified input-bound pixels; "+frame.rotation_cw_deg+"° rotation already applied. Choose a target to place a landmark, or explicitly pick a silhouette interval. No additional rotation or lens transform is performed.";
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyPointsImageWorker)fail(error);};
    current.postMessage({request:id,op:"review-body-fit-image",image,review:frame.image_review},[image]);
  } catch(error) {fail(error);}
}
function stopBodyFit() {
  bodyFitWorker?.terminate(); bodyFitWorker=null; bodyFitBusy=false; controls();
}
// Names and paths follow ftx_body::fit::TAPE_FIELDS. Only the accepted-shape
// evaluator supplies numbers, including which sections could actually be cut.
const tapePaths=new Map(Object.entries({
  stature:"Standing height from floor to crown",
  chest:"Girth 10 mm below the armpit landmark",
  waist:"Girth at the natural waist",
  hip:"Fullest seat girth below the waist",
  waist_height:"Floor to waist level",
  crotch_height:"Floor to crotch level",
  thigh:"Fullest right thigh girth 5–40 mm below the crotch",
  knee:"Right leg girth at the knee joint",
  calf:"Fullest right calf girth",
  ankle:"Narrowest right lower leg girth above the ankle",
  upper_arm:"Right arm girth 27.5% of the way from shoulder point to wrist",
  wrist:"Right wrist girth",
  arm_length:"Right shoulder point to wrist along the straight arm",
  knee_height:"Floor to knee joint",
  back_neck_to_waist:"C7 down the centre back to the waist along the surface",
  neck_base:"Girth around the base of the neck",
  head:"Fullest horizontal head girth",
  shoulder_length:"Side neck point over the shoulder to the shoulder point",
  across_back:"Between shoulder points across the back 15 mm below them",
  total_crotch_length:"Front waist through the crotch to the back waist",
  outseam:"Side waist over the right hip then straight down to the floor"
}));
let tapeWorker=null, tapeSnapshot=null, tapeRevealed=false;
const tapeExcluded=new Set();
const tapeFields=new Map(), tapeUrls=[];
function withdrawTapes() {
  tapeWorker?.terminate(); tapeWorker=null;
  revoke(tapeUrls); $("bodyTapeDownloads").replaceChildren(); $("bodyTapeResults").replaceChildren();
  $("bodyTapeSummary").textContent=$("bodyTapeError").textContent="";
  $("bodyTapeCompare").disabled=!tapeFields.size;
  $("bodyTapeInspect").disabled=false;
}
function tapeChoices() {
  const names=[...tapePaths.keys()].filter(name=>!tapeExcluded.has(name) && !tapeFields.has(name));
  $("bodyTapeName").replaceChildren(...names.map(name=>captureOption(name,name.replaceAll("_"," "))));
  $("bodyTapeAdd").disabled=!names.length;
  withdrawTapes();
}
function clearTapes() {
  tapeFields.clear(); $("bodyTapeFields").replaceChildren();
  $("bodyTapeMethod").value=$("bodyTapeCount").value=""; $("bodyTapeConsent").checked=false;
  tapeChoices();
}
$("bodyTapeClear").onclick=clearTapes;
$("bodyTapeForm").addEventListener("input",e=>{if(e.target!==$("bodyTapeName")) withdrawTapes();});
$("bodyTapeAdd").onclick=()=>{
  const name=$("bodyTapeName").value;
  if(!tapePaths.has(name) || tapeExcluded.has(name) || tapeFields.has(name)) return;
  const group=document.createElement("fieldset"), legend=document.createElement("legend");
  legend.textContent=name.replaceAll("_"," ")+" · "+tapePaths.get(name); group.append(legend);
  const field=(title,key)=>{
    const label=document.createElement("label"), input=document.createElement("input");
    input.id="bodyTape-"+key+"-"+name; input.autocomplete="off"; input.maxLength=160;
    label.append(title,input); group.append(label); return input;
  };
  const limit=field("Max absolute error (mm) ","limit"), readings=field("Readings (mm) ","readings");
  limit.inputMode="decimal";
  const remove=document.createElement("button"); remove.textContent="Remove";
  remove.onclick=()=>{tapeFields.delete(name); group.remove(); tapeChoices();};
  group.append(remove); $("bodyTapeFields").append(group);
  tapeFields.set(name,{limit,readings}); tapeChoices();
};
function tapeTrial() {
  const method=$("bodyTapeMethod").value.trim(), repeats=Number($("bodyTapeCount").value);
  if(!method || !Number.isInteger(repeats) || repeats<1 || repeats>10 || !tapeFields.size || !$("bodyTapeConsent").checked) {
    throw Error("Describe the method, choose 1 to 10 repeats, add a dimension and confirm independent readings for this wearer.");
  }
  const dimensions=[...tapeFields].map(([name,{limit,readings}])=>{
    const ticks=value=>{
      const n=Number(value)*10;
      if(!/^\d+(?:\.\d)?$/.test(value) || !Number.isSafeInteger(n) || n<=0 || n>Number.MAX_SAFE_INTEGER/2) {
        throw Error(`Enter positive ${name} values in mm with at most one decimal place.`);
      }
      return n;
    };
    const tokens=readings.value.trim().split(/\s+/);
    if(tapeExcluded.has(name) || tokens.length!==repeats) throw Error(`Supply ${repeats} independent readings for ${name}. Use ? for each missed repeat.`);
    return {name,limit:ticks(limit.value.trim()),values:tokens.map(t=>t==="?"?null:ticks(t))};
  });
  return {method,repeats,dimensions};
}
function publishTapes({shape_source,model_sha256,provenance,tape_evaluation,readings_mm},trial) {
  const result={shape_source,model_sha256,provenance,tape_evaluation,excluded_tapes:[...tapeExcluded],
    previously_revealed_here:tapeRevealed,dimensions:[]};
  const container=$("bodyTapeResults");
  const add=(parent,tag,text)=>{
    const node=document.createElement(tag); node.textContent=text; parent.append(node); return node;
  };
  const table=(headers)=>{
    const root=add(container,"table",""), head=add(root,"tr","");
    headers.forEach(h=>add(head,"th",h));
    return (values,miss=false)=>{
      const row=add(root,"tr","");
      values.forEach(v=>add(row,"td",String(v)));
      if(miss) row.className="miss";
    };
  };
  const estimate=name=>{
    if(!Object.hasOwn(readings_mm,name)) return null;
    const mm=readings_mm[name];
    if(!Number.isFinite(mm) || mm<=0) throw Error(`Invalid model reading for ${name}.`);
    return mm;
  };
  const shown=mm=>mm===null?"—":String(Number(mm.toFixed(3)));
  let summary;
  if(!trial) {
    const row=table(["Dimension","Model path","MODEL_FIT (mm)"]);
    for(const [name,definition] of tapePaths) {
      const model_mm=estimate(name);
      row([name.replaceAll("_"," "),definition,shown(model_mm)],model_mm===null);
      result.dimensions.push({name,definition,model_mm});
    }
    summary=`${result.dimensions.filter(d=>d.model_mm!==null).length} of ${tapePaths.size} model readings available. A dash means unavailable.`;
  } else {
    result.method=trial.method; result.repeats=trial.repeats;
    let within=0, compared=0;
    for(const {name,limit,values} of trial.dimensions) {
      const model_mm=estimate(name), definition=tapePaths.get(name);
      add(container,"h4",`${name.replaceAll("_"," ")} · ${model_mm===null?"Model unavailable":shown(model_mm)+" mm MODEL_FIT"} · limit ±${limit/10} mm`);
      const row=table(["Repeat","Tape mm","Error mm","Result"]);
      const trials=values.map((ticks,i)=>{
        const tape_mm=ticks===null?null:ticks/10;
        const error_mm=tape_mm===null || model_mm===null?null:model_mm-tape_mm;
        // Compare to the decimal endpoints directly, without rounding the model or subtracting nearly equal floats.
        const status=tape_mm===null?"Missing":model_mm===null?"Unavailable":
          model_mm>=(ticks-limit)/10 && model_mm<=(ticks+limit)/10?"Within":"Outside";
        row([i+1,shown(tape_mm),shown(error_mm),status],status!=="Within");
        if(status==="Within") within++;
        return {tape_mm,error_mm,absolute_error_mm:error_mm===null?null:Math.abs(error_mm),status};
      });
      const errors=trials.flatMap(t=>t.error_mm===null?[]:[t.error_mm]);
      compared+=errors.length;
      const mean_error_mm=errors.length?errors.reduce((a,b)=>a+b,0)/errors.length:null;
      const max_abs_error_mm=errors.length?Math.max(...errors.map(Math.abs)):null;
      add(container,"p",`Compared ${errors.length}/${trial.repeats}. Mean signed error ${shown(mean_error_mm)} mm. Largest absolute error ${shown(max_abs_error_mm)} mm.`);
      result.dimensions.push({name,definition,model_mm,limit_mm:limit/10,trials,mean_error_mm,max_abs_error_mm});
    }
    const planned=trial.dimensions.length*trial.repeats;
    result.coverage={planned,compared,within,outside:compared-within,uncompared:planned-compared};
    result.passed=within===planned;
    summary=`${result.passed?"All within limits":"Check failed"}. ${within}/${planned} within limits, ${compared-within} outside, ${planned-compared} could not be compared.`;
  }
  if(tape_evaluation.reason) add(container,"p",tape_evaluation.reason);
  if(tapeRevealed && trial) summary+=" Estimates were already shown for this fit.";
  tapeRevealed=true;
  $("bodyTapeSummary").textContent=summary;
  link($("bodyTapeDownloads"),JSON.stringify(result,null,2),trial?"independent-tapes.json":"body-estimates.json","application/json",tapeUrls);
}
function runTapes(compare) {
  withdrawTapes();
  if(!bodyFitSources) return;
  const fail=e=>{withdrawTapes(); $("bodyTapeError").textContent=String(e.message || e);};
  try {
    const trial=compare?tapeTrial():null;
    // Both views use the same immutable shape. Editing private observations
    // needs only another comparison, even on a large converted model.
    if(tapeSnapshot) {publishTapes(tapeSnapshot,trial); return;}
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"});
    tapeWorker=current; $("bodyTapeCompare").disabled=$("bodyTapeInspect").disabled=true;
    current.onmessage=({data:m})=>{
      if(current!==tapeWorker || m.request!==bodyFitTicket) return;
      if(m.type==="progress") {$("bodyTapeSummary").textContent=m.text; return;}
      withdrawTapes();
      if(m.type==="error") {fail(m); return;}
      try {publishTapes(m,trial); tapeSnapshot=m;} catch(e) {fail(e);}
    };
    current.onerror=e=>{if(current===tapeWorker) fail(e);};
    current.postMessage({request:bodyFitTicket,op:"body-tapes",fit:bodyFitSources.fit,model:bodyFitSources.model});
  } catch(e) {fail(e);}
}
$("bodyTapeCompare").onclick=()=>runTapes(true);
$("bodyTapeInspect").onclick=()=>runTapes(false);
for(const id of ["bodyFitPredictionDetails","bodyFitReportDetails"]) {
  $(id).addEventListener("toggle",()=>{if($(id).open && bodyFitSources) tapeRevealed=true;});
}
function withdrawBodyFit() {
  bodyFitSources=null;
  $("bodyFitPredictionDetails").open=$("bodyFitReportDetails").open=false;
  tapeSnapshot=null; tapeRevealed=false; tapeExcluded.clear(); clearTapes();
  $("bodyTapePanel").hidden=true; $("bodyTapePanel").open=false; $("bodyTapeExcluded").textContent="";
  if(bodyFitTransfer) bodyFitTransfer.sources=null;
  withdrawBodyReview(); $("bodyFitReview").hidden=true; $("bodyFitReviewFrame").replaceChildren();
  ++bodyFitTicket; stopBodyFit(); revoke(bodyFitUrls);
  $("bodyFitDownloads").replaceChildren(); $("bodyFitResult").hidden=true;
  $("bodyFitAttempts").replaceChildren(); $("bodyFitChecks").replaceChildren();
  for(const id of ["bodyFitError","bodyFitReport","bodyFitSummary","bodyFitUse","bodyFitPredictions","bodyFitFlags"]) $(id).textContent="";
}
function publishBodyFit(text,input,iterations,maxEvaluations,modelSnapshot) {
  // Only presentation parses JSON. Downloads retain the original Rust bytes, including full-u64
  // source identities; no model prediction is passed to the measurement-fusion handoff.
  const report=JSON.parse(text), accepted=report.status==="ACCEPTED", saved=input===null;
  if(report.schema!=="ftx-body-fit/1" || !Array.isArray(report.input?.frames) ||
      !Array.isArray(report.attempts) || !Array.isArray(report.flags) ||
      !Array.isArray(report.model?.measurements) || accepted!==(report.solution!=null) || (saved && !accepted)) {
    throw Error("The engine did not return a consistent body-fit report.");
  }
  const row=(parent,values)=>{
    const tr=document.createElement("tr");
    for(const value of values) {const td=document.createElement("td");td.textContent=String(value);tr.append(td);}
    parent.append(tr);
  };
  const flags=[...report.flags,...(report.advisories || [])];
  for(const [i,attempt] of report.attempts.entries()) {
    const costs=attempt.cost_history;
    row($("bodyFitAttempts"),[i+1,attempt.status,attempt.model_evaluations,
      costs.length?`${costs[0]} / ${costs.at(-1)}`:"Unavailable"]);
    for(const check of attempt.checks) row($("bodyFitChecks"),[i+1,check.frame?.stream ?? "Tape",
      check.name,check.partition,`${check.residual ?? "Unavailable"} / ${check.limit} ${check.unit}`,check.passed?"Pass":"Fail"]);
    for(const flag of attempt.flags) flags.push(`Start ${i+1}: ${flag}`);
  }
  if(report.input.frames.some(frame=>Object.hasOwn(frame || {},"fixed_pose") && frame.fixed_pose!==null && !checkedFixedPose(frame.fixed_pose))) {
    throw Error("The engine returned invalid fixed pose controls.");
  }
  const fixedFrames=report.input.frames.flatMap((frame,i)=>frame?.fixed_pose
    ? [`Frame ${i+1} (${Object.keys(frame.fixed_pose.values).sort().join(", ")}; evidence: ${frame.fixed_pose.evidence})`] : []);
  const fixedSummary=fixedFrames.length
    ? ` Prescribed fixed pose constraints on ${fixedFrames.length} frame(s): ${fixedFrames.join("; ")}; zero spread on fixed controls is by constraint, not inferred precision.`
    : "";
  $("bodyFitSummary").textContent=`${saved?"Saved report: ":""}${report.status}: ${report.input.frames.length} frames, ${report.attempts.length} starts, ${report.model_evaluations} model evaluations.${fixedSummary}`;
  $("bodyFitUse").textContent=accepted?
    "Accepted shape available. Continue in Pattern Workbench with this exact report and model, then choose garment and measurement evidence and confirm the wearer before body checks or draping. The downloads also work in either workbench.":
    "No accepted shape was published. Keep the diagnostic report and resolve the reported evidence or numerical failures before trying again.";
  $("bodyFitPredictions").textContent=accepted && report.solution.predicted_measurements_m.length?
    "MODEL_FIT predictions (mm):\n"+report.model.measurements.map((name,i)=>`${name}: ${report.solution.predicted_measurements_m[i]*1000}`).join("\n"):"";
  $("bodyFitPredictionDetails").hidden=!$("bodyFitPredictions").textContent;
  $("bodyFitFlags").textContent=[...flags,report.no_claim].filter(Boolean).join("\n");
  $("bodyFitReport").textContent=text;
  link($("bodyFitDownloads"),text,"body-fit-report.json","application/json",bodyFitUrls);
  if(!saved) {
    link($("bodyFitDownloads"),input,"body-fit-input.json","application/json",bodyFitUrls);
    link($("bodyFitDownloads"),JSON.stringify({iterations,max_model_evaluations:maxEvaluations}),"body-fit-options.json","application/json",bodyFitUrls);
  }
  $("bodyFitResult").hidden=false;
  $("bodyFitStatus").textContent=saved?"Saved accepted fit loaded; no fitting was run. Inspect the frames and saved residuals before reuse.":
    accepted?"Body fit accepted; review every start and held-out residual before reuse.":
      "Body fit finished without an accepted shape. Review all diagnostics.";
  bodyFitSources=accepted?{fit:new Blob([text],{type:"application/json"}),model:modelSnapshot}:null;
  $("bodyFitReview").hidden=!accepted;
  if(accepted) {
    // A CHECK tape can veto acceptance. Neither it nor a FIT target is an independent trial here.
    if(Array.isArray(report.input.measurements)) {
      for(const m of report.input.measurements) tapeExcluded.add(m.name);
      for(const attempt of report.attempts) for(const c of attempt.checks) if(c.frame==null) tapeExcluded.add(c.name);
      $("bodyTapeExcluded").textContent=tapeExcluded.size?
        "Already used in fitting or acceptance and excluded here — "+[...tapeExcluded].join(", "):"No tape observations supplied to the fit.";
      $("bodyTapePanel").hidden=false; tapeChoices();
    }
    $("bodyFitReviewHeading").textContent="Inspect an accepted frame";
    for(const [i,frame] of report.input.frames.entries()) {
      const option=document.createElement("option"); option.value=String(i);
      option.textContent="Frame "+(i+1)+": "+frame.frame.stream; $("bodyFitReviewFrame").append(option);
    }
    $("bodyFitReviewFrame").value="0";
    $("bodyFitReviewStatus").textContent="Choose a frame to inspect its full posed mesh and original observations without fitting again.";
  }
  controls();
}
function stopBodyReview() {
  bodyReviewWorker?.terminate(); bodyReviewWorker=null; bodyReviewBusy=false; controls();
}
function withdrawBodyReview() {
  ++bodyReviewTicket; bodyReviewValue=null; bodyReviewText=null; stopBodyReview(); withdrawBodyReviewImage(); revoke(bodyReviewUrls);
  $("bodyFitReviewCanvas").hidden=true; $("bodyFitReviewDownloads").replaceChildren();
  $("bodyFitStartDetails").hidden=true; $("bodyFitReviewChecks").replaceChildren();
  $("bodyFitReviewImageSource").textContent="Inspect a frame to check whether its original capture photograph is available.";
  for(const id of ["bodyFitReviewStatus","bodyFitReviewSummary","bodyFitReviewError","bodyFitReviewParameters","bodyFitReviewDiagnostics"]) $(id).textContent="";
}
function isStartReview() {return bodyReviewValue?.schema==="ftx-body-start-frame-review/1";}
function withdrawBodyReviewImage(clearFile=true) {
  ++bodyReviewImageTicket; bodyReviewImageWorker?.terminate(); bodyReviewImageWorker=null; bodyReviewImageBusy=false;
  bodyReviewBitmap?.close(); bodyReviewBitmap=null;
  if(clearFile) $("bodyFitReviewImage").value="";
  for(const id of ["bodyFitReviewImageStatus","bodyFitReviewImageError"]) $(id).textContent="";
  drawBodyReview(); controls();
}
function drawBodyReview() {
  if(!bodyReviewValue) return;
  const v=bodyReviewValue, canvas=$("bodyFitReviewCanvas"), [w,h]=v.image_size_px;
  const scale=Math.min(1,1600/Math.max(w,h));
  canvas.width=Math.max(1,Math.round(w*scale)); canvas.height=Math.max(1,Math.round(h*scale));
  const c=canvas.getContext("2d"), xy=p=>[p[0]*canvas.width/w,p[1]*canvas.height/h];
  const line=(a,b)=>{c.moveTo(...xy(a));c.lineTo(...xy(b));};
  c.fillStyle="white"; c.fillRect(0,0,canvas.width,canvas.height);
  if(bodyReviewBitmap) c.drawImage(bodyReviewBitmap,0,0,canvas.width,canvas.height);
  if($("bodyFitReviewMesh").checked) {
    c.strokeStyle="#b4bdc8"; c.fillStyle="#b4bdc8"; c.lineWidth=0.5; c.beginPath();
    if(v.projection_kind==="straight_edges") {
      for(const triangle of v.triangles) {
        const points=triangle.map(i=>v.projected_vertices_px[i]);
        if(points.every(p=>p!==null)) {line(points[0],points[1]);line(points[1],points[2]);line(points[2],points[0]);}
      }
      c.stroke();
    } else {
      for(const p of v.projected_vertices_px) if(p!==null) {const [x,y]=xy(p);c.fillRect(x,y,1,1);}
    }
  }
  for(const {observation:o,comparison:p} of v.silhouette?.lines || []) {
    const point=t=>o.axis==="horizontal"?[t,o.at_px]:[o.at_px,t];
    for(const [runs,color,width] of [[o.intervals_px,"#b45309",5],[p?.predicted_intervals_px || [],"#0369a1",2]]) {
      c.strokeStyle=color; c.lineWidth=width; c.beginPath();
      for(const [lo,hi] of runs) line(point(lo),point(hi)); c.stroke();
    }
    c.fillStyle="#111"; c.font="12px system-ui";
    c.fillText(o.partition==="held_out"?"CHECK":"FIT",...xy(point(0)));
  }
  for(const p of v.keypoints) {
    const a=xy(p.observed_px), b=p.predicted_px?xy(p.predicted_px):null;
    if(b) {c.lineWidth=1; c.strokeStyle="#666"; c.beginPath(); c.moveTo(...a); c.lineTo(...b); c.stroke();}
    c.strokeStyle="#b45309"; c.lineWidth=2; c.beginPath(); c.arc(...a,4,0,2*Math.PI); c.stroke();
    if(b) {c.strokeStyle="#0369a1"; c.beginPath(); c.moveTo(b[0]-4,b[1]); c.lineTo(b[0]+4,b[1]);
      c.moveTo(b[0],b[1]-4); c.lineTo(b[0],b[1]+4); c.stroke();}
    c.fillStyle="#111"; c.font="12px system-ui";
    const residual=Number.isFinite(p.residual_px)?p.residual_px.toFixed(3)+" px":"projection unavailable";
    c.fillText(p.name+" ("+(p.partition==="held_out"?"CHECK":"FIT")+", "+residual+")",a[0]+6,a[1]-6);
  }
  canvas.hidden=false;
}
function publishBodyReview(text,index,startIndex=null) {
  const v=JSON.parse(text), initial=startIndex!==null;
  if(v.schema!==(initial?"ftx-body-start-frame-review/1":"ftx-body-frame-review/1") || v.frame_index!==index || typeof v.frame_label!=="string" ||
      !(typeof v.mesh_obj==="string" || initial && v.mesh_obj===null) || !Array.isArray(v.image_size_px) || v.image_size_px.length!==2 ||
      v.image_size_px.some(n=>!Number.isSafeInteger(n) || n<=0) || !Array.isArray(v.keypoints) ||
      !Array.isArray(v.triangles) || !Array.isArray(v.projected_vertices_px) ||
      !["straight_edges","distorted_vertices"].includes(v.projection_kind) || initial &&
      (v.status!=="INITIALIZATION_REVIEW" || v.body_fitted!==false || v.start_index!==startIndex ||
       !Number.isSafeInteger(v.start_count) || v.start_count<1 || v.start_count>4 || startIndex>=v.start_count ||
       !Number.isSafeInteger(v.frame_count) || v.frame_count<2 || v.frame_count>8 || index>=v.frame_count ||
       !Array.isArray(v.shape_parameters) || !Array.isArray(v.shape_values) || v.shape_parameters.length!==v.shape_values.length ||
       !Array.isArray(v.pose_parameters) || !Array.isArray(v.pose_values) || v.pose_parameters.length!==v.pose_values.length ||
       !Array.isArray(v.diagnostics))) {
    throw Error("The engine did not return the requested body-frame review.");
  }
  if(Object.hasOwn(v,"fixed_pose") && !checkedFixedPose(v.fixed_pose,initial?v.pose_parameters:null,initial?v.pose_values:null)) {
    throw Error("The engine returned invalid fixed pose controls.");
  }
  bodyReviewValue=v; bodyReviewText=text; drawBodyReview();
  $("bodyFitReviewHeading").textContent=initial?"Declared initialization — no fitted body":"Inspect an accepted frame";
  $("bodyFitReviewImageSource").textContent=v.source_image?
    "Capture photograph: "+v.source_image.image_name+". "+(capturedBodyImage(v.source_image.image_name)?
      "The matching capture image is ready to verify here.":"Choose the matching PNG or JPEG below to inspect it behind the projections."):
    "This frame has no retained original-image identity. Photograph review requires a capture-backed prepared input or saved capture report.";
  const name=(initial?"body-fit-start-"+String(startIndex).padStart(4,"0")+"-frame-":"body-fit-frame-")+String(index).padStart(4,"0");
  link($("bodyFitReviewDownloads"),text,name+".json","application/json",bodyReviewUrls);
  if(v.mesh_obj!==null) link($("bodyFitReviewDownloads"),v.mesh_obj,name+".obj","text/plain",bodyReviewUrls);
  $("bodyFitReviewStatus").textContent=initial?
    "INITIALIZATION_REVIEW: start "+(startIndex+1)+" of "+v.start_count+", frame "+(index+1)+" of "+v.frame_count+" ("+v.frame_label+"). No optimization or acceptance was performed.":
    v.frame_label+": full-mesh evidence rechecked without another fit.";
  const fixedReviewText=!initial && v.fixed_pose
    ? " Fixed pose controls on this frame: "+Object.keys(v.fixed_pose.values).sort().map(k=>`${k}=${v.fixed_pose.values[k]}`).join(", ")+
      ` (evidence: ${v.fixed_pose.evidence}; caller assumption, not measured precision).`
    : "";
  $("bodyFitReviewSummary").textContent=v.projected_vertices_px.length+" vertices, "+v.triangles.length+" faces. "+
    v.unprojectable_vertices+" vertices cannot be projected in this camera and are omitted from the drawing. "+
    (v.mesh_obj===null?"No usable mesh was produced; review every diagnostic below. ":"The OBJ retains the full mesh. ")+
    (v.projection_kind==="distorted_vertices"?"Distorted camera: only projected vertices are drawn, because straight image edges would be misleading. ":"")+v.no_claim+fixedReviewText;
  if(initial) {
    $("bodyFitStartDetails").hidden=false;
    const fixedValues=v.fixed_pose?.values ?? {};
    const values=(parameters,selected,isPose=false)=>parameters.map((p,i)=>p.name+": "+selected[i]+(p.unit?" "+p.unit:"")+
      " ("+p.lower+" < value < "+p.upper+")"+(isPose && Object.hasOwn(fixedValues,p.name)?" [FIXED — caller assumption]":"")).join("\n");
    const fixedBlock=v.fixed_pose
      ? "\n\nFixed pose constraints (caller assumption; not measured anatomy or physical fit)\nEvidence: "+v.fixed_pose.evidence
      : "";
    $("bodyFitReviewParameters").textContent="Shared shape\n"+values(v.shape_parameters,v.shape_values)+
      "\n\nFrame pose\n"+values(v.pose_parameters,v.pose_values,true)+fixedBlock;
    const row=values=>{
      const tr=document.createElement("tr");
      for(const value of values) {const td=document.createElement("td");td.textContent=String(value);tr.append(td);}
      $("bodyFitReviewChecks").append(tr);
    };
    for(const p of v.keypoints) row([p.name,p.partition==="held_out"?"CHECK":"FIT",
      Number.isFinite(p.residual_px)?p.residual_px+" px":"Unavailable",p.projection_refusal?JSON.stringify(p.projection_refusal):""]);
    for(const line of v.silhouette?.lines || []) row([line.observation.axis+" at "+line.observation.at_px+" px",
      line.observation.partition==="held_out"?"CHECK":"FIT",line.comparison?JSON.stringify(line.comparison):"Unavailable","Silhouette slice"]);
    $("bodyFitReviewDiagnostics").textContent=v.diagnostics.length?JSON.stringify(v.diagnostics,null,2):"No model or projection refusals reported. This is an initialization, not an accepted body.";
  }
  controls();
}
async function runBodyReviewImage() {
  if(bodyReviewImageBusy || bodyReviewBusy || bodyFitBusy || !bodyReviewText || !bodyReviewValue?.source_image) return;
  const file=$("bodyFitReviewImage").files[0] || capturedBodyImage(bodyReviewValue?.source_image?.image_name);
  const review=bodyReviewText, value=bodyReviewValue;
  withdrawBodyReviewImage(false); const id=bodyReviewImageTicket;
  const fail=error=>{
    if(id!==bodyReviewImageTicket || review!==bodyReviewText) return;
    withdrawBodyReviewImage(false); $("bodyFitReviewImageError").textContent=String(error.message || error);
    $("bodyFitReviewImageStatus").textContent=isStartReview()?"No photograph shown; the declared start and fit inputs are unchanged.":
      "No photograph shown; the frame review and accepted fit are unchanged.";
  };
  try {
    if(!file || file.size===0 || file.size>128*1024*1024 || new Blob([review]).size>16*1024*1024 ||
        value.image_size_px[0]*value.image_size_px[1]>40000000) {
      throw Error("Choose the matching PNG or JPEG up to 128 MiB and 40 million pixels, with a frame review up to 16 MiB.");
    }
    bodyReviewImageBusy=true; controls(); $("bodyFitReviewImageStatus").textContent="Reading the input-bound photograph…";
    const image=await file.arrayBuffer();
    if(id!==bodyReviewImageTicket || review!==bodyReviewText) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyReviewImageWorker=current;
    current.onmessage=async({data:m})=>{
      if(current!==bodyReviewImageWorker || m.request!==bodyReviewImageTicket) return;
      if(m.type==="progress") {$("bodyFitReviewImageStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      current.terminate(); bodyReviewImageWorker=null;
      try {
        if(!(m.preview instanceof Uint8Array) || m.preview.byteLength===0) throw Error("The engine did not return a verified photograph preview.");
        const decoded=await createImageBitmap(new Blob([m.preview],{type:"image/png"}),{imageOrientation:"none"});
        if(id!==bodyReviewImageTicket || review!==bodyReviewText) {decoded.close();return;}
        const [w,h]=value.image_size_px;
        if(decoded.width!==w || decoded.height!==h) {decoded.close();throw Error("The verified photograph preview does not match the frame's stored pixel dimensions.");}
        bodyReviewBitmap=decoded; bodyReviewImageBusy=false; drawBodyReview(); controls();
        $("bodyFitReviewImageStatus").textContent="Verified capture photograph: "+value.source_image.image_name+". "+
          w+" × "+h+" stored pixels; "+value.rotation_cw_deg+"° clockwise rotation already applied. SHA-256 "+
          value.source_image.image_sha256+(isStartReview()?". Visual inspection does not fit or accept a body.":". Visual inspection does not change the accepted fit.");
      } catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyReviewImageWorker)fail(error);};
    current.postMessage({request:id,op:"review-body-fit-image",review,image},[image]);
  } catch(error) {fail(error);}
}
async function runBodyStartReview() {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView || bodyReviewBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || bodyPointsBusy || bodyPointsPending || bodyPreparedSource?.start_count===0) return;
  const inputFile=bodyInputFile(), modelFile=$("bodyFitModel").files[0];
  const startText=$("bodyFitStartIndex").value, frameText=$("bodyFitStartFrame").value;
  const startIndex=Number(startText)-1, frameIndex=Number(frameText)-1;
  withdrawBodyReview(); const id=bodyReviewTicket;
  $("bodyFitReview").hidden=false; $("bodyFitReviewHeading").textContent="Declared initialization — no fitted body";
  const fail=error=>{
    if(id!==bodyReviewTicket) return;
    withdrawBodyReview(); $("bodyFitReviewError").textContent=String(error.message || error);
    $("bodyFitReviewStatus").textContent="Initialization preview refused; no fitting was run. Existing fit results are unchanged.";
  };
  try {
    if(!inputFile || inputFile.size>16*1024*1024 || !modelFile || modelFile.size===0 || modelFile.size>512*1024*1024 ||
        !startText.trim() || !Number.isSafeInteger(startIndex) || startIndex<0 || startIndex>3 ||
        !frameText.trim() || !Number.isSafeInteger(frameIndex) || frameIndex<0 || frameIndex>7) {
      throw Error("Choose prepared observations up to 16 MiB, a converted model up to 512 MiB, and a declared start (1–4) and frame (1–8).");
    }
    bodyReviewBusy=true; controls(); $("bodyFitReviewStatus").textContent="Reading the declared starts and exact model for a preview…";
    const input=await bodyInputText(inputFile);
    if(id!==bodyReviewTicket) return;
    const model=await modelFile.arrayBuffer();
    if(id!==bodyReviewTicket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyReviewWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyReviewWorker || m.request!==bodyReviewTicket) return;
      if(m.type==="progress") {$("bodyFitReviewStatus").textContent=m.text;return;}
      if(m.type==="error") {fail(m.message);return;}
      stopBodyReview();
      try {publishBodyReview(m.report,frameIndex,startIndex);} catch(error) {fail(error);}
    };
    current.onerror=error=>{if(current===bodyReviewWorker)fail(error);};
    current.postMessage({request:id,op:"review-body-fit-start",model,input,startIndex,frameIndex},[model]);
  } catch(error) {fail(error);}
}
async function runBodyReview() {
  if(bodyReviewBusy || bodyFitBusy || !bodyFitSources) return;
  const source=bodyFitSources, index=Number($("bodyFitReviewFrame").value);
  withdrawBodyReview(); const id=bodyReviewTicket;
  $("bodyFitReviewHeading").textContent="Inspect an accepted frame";
  try {
    if(!$("bodyFitReviewFrame").value.trim() || !Number.isSafeInteger(index) || index<0 || index>7 || source.fit.size>16*1024*1024) {
      throw Error("Choose an accepted frame and a report no larger than 16 MiB.");
    }
    bodyReviewBusy=true; controls(); $("bodyFitReviewStatus").textContent="Reading the accepted report and exact evaluated model…";
    const report=await source.fit.text();
    if(id!==bodyReviewTicket || source!==bodyFitSources) return;
    const model=await source.model.arrayBuffer();
    if(id!==bodyReviewTicket || source!==bodyFitSources) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyReviewWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyReviewWorker || m.request!==bodyReviewTicket) return;
      if(m.type==="progress") {$("bodyFitReviewStatus").textContent=m.text;return;}
      stopBodyReview();
      if(m.type==="error") {$("bodyFitReviewError").textContent=m.message;$("bodyFitReviewStatus").textContent="Frame review refused; the saved fit report is unchanged.";return;}
      try {publishBodyReview(m.report,index);} catch(error) {
        withdrawBodyReview(); $("bodyFitReviewError").textContent=String(error.message || error);
        $("bodyFitReviewStatus").textContent="No frame review published; the saved fit report is unchanged.";
      }
    };
    current.onerror=error=>{
      if(current!==bodyReviewWorker) return;
      withdrawBodyReview(); $("bodyFitReviewError").textContent=error.message;
      $("bodyFitReviewStatus").textContent="Frame review stopped; the saved fit report is unchanged.";
    };
    current.postMessage({request:id,op:"review-body-fit-frame",model,report,frameIndex:index},[model]);
  } catch(error) {
    if(id!==bodyReviewTicket) return;
    withdrawBodyReview(); $("bodyFitReviewError").textContent=String(error.message || error);
  }
}
async function runBodyFit(saved=false) {
  if(bodyCaptureBusy || bodyTargetsBusy || bodyTargetsView || bodyFitBusy || bodyStartsBusy || bodyStartsPending || bodyPointsBusy || bodyPointsPending || (!saved && bodyPreparedSource?.start_count<2)) return;
  const inputFile=saved?$("bodyFitSaved").files[0]:bodyInputFile(), modelFile=$("bodyFitModel").files[0];
  const iterationsText=$("bodyFitIterations").value, evaluationsText=$("bodyFitEvaluations").value;
  const iterations=Number(iterationsText), maxEvaluations=Number(evaluationsText);
  withdrawBodyFit(); const id=bodyFitTicket;
  try {
    if(!inputFile || inputFile.size>16*1024*1024 || !modelFile || modelFile.size===0 || modelFile.size>512*1024*1024) {
      throw Error("Choose "+(saved?"an original accepted fit report":"prepared observations")+" up to 16 MiB and a converted body model up to 512 MiB.");
    }
    if(!saved && (!iterationsText.trim() || !Number.isSafeInteger(iterations) || iterations<1 || iterations>100 ||
        !evaluationsText.trim() || !Number.isSafeInteger(maxEvaluations) || maxEvaluations<1 || maxEvaluations>1000000)) {
      throw Error("Enter 1..100 steps per start and 1..1000000 total model evaluations.");
    }
    bodyFitBusy=true; controls(); $("bodyFitStatus").textContent=saved?"Reading the saved fit and body model…":"Reading the local observations and body model…";
    const input=await (saved?readJsonFile(inputFile):bodyInputText(inputFile));
    if(id!==bodyFitTicket) return;
    const model=await modelFile.arrayBuffer();
    if(id!==bodyFitTicket) return;
    // Retain the evaluated bytes before transfer, independently of the original file and worker.
    const modelSnapshot=new Blob([model],{type:"application/octet-stream"});
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); bodyFitWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==bodyFitWorker || m.request!==bodyFitTicket) return;
      if(m.type==="progress") {$("bodyFitStatus").textContent=m.text; return;}
      stopBodyFit();
      if(m.type==="error") {$("bodyFitError").textContent=m.message; $("bodyFitStatus").textContent=saved?"Saved fit refused; no reusable body published.":"Body fit refused; no report published."; return;}
      try {
        publishBodyFit(saved?input:m.report,saved?null:input,iterations,maxEvaluations,modelSnapshot);
        if(saved) publishBodyReview(m.report,0);
      } catch(error) {
        withdrawBodyFit(); $("bodyFitError").textContent=String(error.message || error);
        $("bodyFitStatus").textContent="No body-fit report published.";
      }
    };
    current.onerror=error=>{
      if(current!==bodyFitWorker) return;
      withdrawBodyFit(); $("bodyFitError").textContent=error.message;
      $("bodyFitStatus").textContent=saved?"Saved-fit loading stopped; open the selected report again.":"Body-fit worker stopped; run the current input again.";
    };
    current.postMessage(saved?{request:id,op:"open-body-fit",report:input,model}:
      {request:id,op:"fit-body",input,model,iterations,maxEvaluations},[model]);
  } catch(error) {
    if(id!==bodyFitTicket) return;
    withdrawBodyFit(); $("bodyFitError").textContent=String(error.message || error);
    $("bodyFitStatus").textContent="No body-fit report published.";
  }
}
function stopTriangulation() {
  triangulationWorker?.terminate(); triangulationWorker=null; triangulationBusy=false; controls();
}
function withdrawTriangulation() {
  ++triangulationTicket; stopTriangulation(); revoke(triangulationUrls);
  $("triangulationDownloads").replaceChildren(); $("triangulationResult").hidden=true;
  for(const id of ["triangulationReport","triangulationSummary","triangulationPoint","triangulationPrecision","triangulationFlags","triangulationError"]) $(id).textContent="";
}
function publishTriangulation(text, input, noise, operation, iterations, lensNoise, sheetNoise, referenceScaleNoise) {
  // Parsed values are display-only. Original input and complete native report text are downloaded
  // unchanged, so full-width frame timestamps never pass through JavaScript serialization.
  const report=JSON.parse(text), bundle=operation==="bundle-adjust", still=operation==="still-window", distance=operation==="triangulate-distance",
    uncertainty=report.conditional_click_uncertainty, lens=report.conditional_lens_uncertainty, sheet=report.conditional_sheet_uncertainty,
    referenceScale=report.conditional_reference_scale_uncertainty;
  if(report.schema!==(still?"ftx-still-window/1":bundle?"ftx-bundle/1":distance?"ftx-triangulation-distance/1":"ftx-triangulation/1") || !Array.isArray(report.flags) ||
    (distance?(!Array.isArray(report.endpoints) || report.endpoints.length!==2 ||
      report.endpoints.some(endpoint=>!Array.isArray(endpoint.triangulation?.reprojection))):
      !Array.isArray(bundle || still?report.checks:report.reprojection))) {
    throw Error("The engine did not return the requested geometry report.");
  }
  if(distance) {
    const requested=JSON.parse(input);
    for(const [field,component] of [["lens_noise",lens],["sheet_noise",sheet],["reference_scale_noise",referenceScale]]) {
      if(requested[field] && !component) throw Error("The engine did not return the requested distance precision component: "+field);
    }
    if(requested.endpoints?.some(endpoint=>endpoint.click_noise) && !uncertainty)
      throw Error("The engine did not return the requested distance click precision.");
    if(report.distance_m!==null && (!Number.isFinite(report.distance_m) || report.distance_m<=0))
      throw Error("The engine did not return a valid straight distance.");
  }
  if(lensNoise && !lens) throw Error("The engine did not return the requested shared-lens uncertainty.");
  if(sheetNoise && !sheet) throw Error("The engine did not return the requested sheet-corner uncertainty.");
  if(referenceScaleNoise && !referenceScale) throw Error("The engine did not return the requested reference-scale uncertainty.");
  const unavailable=[];
  if(uncertainty && uncertainty.status!=="AVAILABLE") unavailable.push("click");
  if(lens && lens.status!=="AVAILABLE") unavailable.push("lens");
  if(sheet && sheet.status!=="AVAILABLE") unavailable.push("sheet-corner");
  if(referenceScale && referenceScale.status!=="AVAILABLE") unavailable.push("reference-scale");
  $("triangulationReport").textContent=text;
  if(still) {
    $("triangulationSummary").textContent=`${report.status}: ${report.input.frames.length} frames, ${report.fit_landmarks} FIT landmarks, ${report.held_out_landmarks} held-out landmarks; supplied motion limit ${report.input.max_motion_mm} mm.`;
    $("triangulationPoint").textContent=report.checks.map(check=>
      `${check.name} (${check.partition}): early/late displacement ${check.motion_mm===null?"unavailable":check.motion_mm+" mm"}; ${check.passed?"passes candidate checks":check.flags.join("; ")}`).join("\n");
    $("triangulationPrecision").textContent="Candidate only: human review must establish stillness of the relevant body region. Sparse tracks do not prove untracked anatomy stayed still; the supplied threshold is not a measurement accuracy bound.";
  } else if(bundle) {
    $("triangulationSummary").textContent=`${report.status}: ${report.input.views.length} cameras, ${report.input.landmarks.length} landmarks, ${report.iterations} accepted steps; requested limit ${iterations}.`;
    if(report.objective_history.length) $("triangulationSummary").textContent+=
      ` FIT normalized residual sum of squares: ${report.objective_history[0]} → ${report.objective_history.at(-1)}.`;
    $("triangulationPoint").textContent=report.solution?
      "Refined landmarks [m, z up]: "+report.solution.landmarks.map(point=>`${point.id}: [${point.position_m.join(", ")}]`).join("; "):
      "No optimized geometry was published. Input positions remain initial guesses.";
    $("triangulationPrecision").textContent="Pixel sigmas weight the fit; no camera, metric-scale or landmark covariance is estimated. Intrinsics and metric controls remain fixed.";
  } else if(distance) {
    $("triangulationSummary").textContent=`${report.status}: ${report.endpoints[0].name} to ${report.endpoints[1].name}. `+
      report.endpoints.map(endpoint=>`${endpoint.name}: ${endpoint.triangulation.fit_views} FIT views, ${endpoint.triangulation.held_out_views} held-out views.`).join(" ");
    $("triangulationPoint").textContent=report.distance_m!==null?`Straight distance [m]: ${report.distance_m}`:"No usable distance was published.";
    const precision=[];
    for(const [label,component] of [["Independent endpoint clicks",uncertainty],["Shared lens",lens],["Shared sheet corners",sheet],["Shared reference scale",referenceScale]]) {
      if(component) precision.push(`${label}: ${component.status}. `+
        (component.sigma_m!==null?`Conditional one-sigma [m]: ${component.sigma_m}.`:"No precision estimate is available."));
    }
    precision.push("Shared camera and scale effects act on both endpoints together. Components stay separate; no total measurement uncertainty, surface tape length or girth is inferred.");
    $("triangulationPrecision").textContent=precision.join("\n");
  } else {
    $("triangulationSummary").textContent=`${report.status}: ${report.fit_views} FIT views, ${report.held_out_views} held-out views.`;
    $("triangulationPoint").textContent=report.point_m?`World point [m, z up]: ${report.point_m.join(", ")}`:"No usable point was published.";
    $("triangulationPrecision").textContent=uncertainty?
    `Conditional click uncertainty: ${uncertainty.status}. `+(uncertainty.sigma_m?`One-sigma x, y, z [m]: ${uncertainty.sigma_m.join(", ")}`:"No covariance estimate is available."):
    "No click uncertainty was requested; a small pixel residual is not a measurement sigma.";
    if(lens) $("triangulationPrecision").textContent+=
      `\nConditional shared-lens uncertainty: ${lens.status}. `+(lens.sigma_m?`Lens-only one-sigma x, y, z [m]: ${lens.sigma_m.join(", ")}. `:"No covariance estimate is available. ")+
      (lens.input?.schema==="ftx-triangulation-lens-noise/2"?
        "Camera poses are replayed from the retained sheet observations; direct lens and induced pose effects form one shared-lens component.":
        "Camera centers and rotations remain fixed.");
    if(sheet) $("triangulationPrecision").textContent+=
      `\nConditional sheet-corner uncertainty: ${sheet.status}. `+
      (sheet.sigma_m?`Sheet-only one-sigma x, y, z [m]: ${sheet.sigma_m.join(", ")}. `:"No covariance estimate is available. ")+
      (sheet.covariance_m2?`Sheet-only covariance [m²], rows x, y, z: ${sheet.covariance_m2.rows.map(row=>`[${row.join(", ")}]`).join("; ")}. `:"")+
      "Sheet-corner noise changes each camera pose at fixed lens parameters; measurement clicks are excluded from this component.";
    if(referenceScale) $("triangulationPrecision").textContent+=
      `\nConditional reference-scale uncertainty: ${referenceScale.status}. `+
      (referenceScale.sigma_m?`Scale-only one-sigma x, y, z [m]: ${referenceScale.sigma_m.join(", ")}. `:"No covariance estimate is available. ")+
      (referenceScale.covariance_m2?`Scale-only covariance [m²], rows x, y, z: ${referenceScale.covariance_m2.rows.map(row=>`[${row.join(", ")}]`).join("; ")}. `:"")+
      "One uniform reference-scale error is shared by all views about the stationary sheet origin; adding views does not average it away.";
    if(referenceScale) $("triangulationPrecision").textContent+=
      "\nClick, shared-lens, sheet-corner and reference-scale components are reported separately; no total measurement uncertainty is inferred.";
    else if(lens || sheet) $("triangulationPrecision").textContent+=
      "\nClick, shared-lens and sheet-corner components are reported separately; no total measurement uncertainty is inferred.";
  }
  const endpointFlags=distance?report.endpoints.flatMap(endpoint=>
    [...(endpoint.triangulation.flags || []),...(endpoint.triangulation.advisories || [])].map(flag=>`${endpoint.name}: ${flag}`)):[];
  $("triangulationFlags").textContent=[...report.flags,...(report.advisories || []),...endpointFlags,...(uncertainty?.flags || []),...(lens?.flags || []),...(sheet?.flags || []),...(referenceScale?.flags || []),report.no_claim,uncertainty?.no_claim,lens?.no_claim,sheet?.no_claim,referenceScale?.no_claim].filter(Boolean).join(" ");
  const name=still?"still-window":bundle?"bundle":distance?"triangulation-distance":"triangulation";
  link($("triangulationDownloads"),text,name+".json","application/json",triangulationUrls);
  link($("triangulationDownloads"),input,name+"-input.json","application/json",triangulationUrls);
  if(noise) link($("triangulationDownloads"),noise,"triangulation-click-noise.json","application/json",triangulationUrls);
  if(lensNoise) link($("triangulationDownloads"),lensNoise,"triangulation-lens-noise.json","application/json",triangulationUrls);
  if(sheetNoise) link($("triangulationDownloads"),sheetNoise,"triangulation-sheet-noise.json","application/json",triangulationUrls);
  if(referenceScaleNoise) link($("triangulationDownloads"),referenceScaleNoise,"triangulation-reference-scale-noise.json","application/json",triangulationUrls);
  if(bundle) link($("triangulationDownloads"),iterations,"bundle-iterations.txt","text/plain",triangulationUrls);
  $("triangulationResult").hidden=false;
  $("triangulationStatus").textContent=still?
    (report.status==="STILL_CANDIDATE"?"Still-window candidate only; human review is required before declaring capture evidence.":"Still-window checks did not pass. Review motion and geometry diagnostics; no stillness assertion was created."):
    bundle?
    (report.solution?"Anchored geometry accepted; review every held-out check and the local-solve assumptions.":"Refinement was not accepted. Diagnostics are available; no optimized geometry was published."):
    (distance?report.distance_m!==null:report.point_m)?
    (unavailable.length?`Geometry accepted; requested ${unavailable.join(" and ")} uncertainty is unavailable. Review diagnostics.`:
      "Conditional geometry available; review calibration, capture and every held-out check."):
    (distance?"Geometry was not accepted. Diagnostics are available; no usable distance was published.":
      "Geometry was not accepted. Diagnostics are available; no usable point was published.");
}
async function runTriangulation() {
  if(triangulationBusy) return;
  const operation=$("geometryOperation").value, bundle=operation==="bundle-adjust", still=operation==="still-window", distance=operation==="triangulate-distance", iterations=bundle?$("bundleIterations").value:"";
  const inputFile=$("triangulationInput").files[0], noiseFile=operation==="triangulate"?$("triangulationNoise").files[0]:null,
    lensFile=operation==="triangulate"?$("triangulationLensNoise").files[0]:null,
    sheetFile=operation==="triangulate"?$("triangulationSheetNoise").files[0]:null,
    referenceScaleFile=operation==="triangulate"?$("triangulationReferenceScaleNoise").files[0]:null;
  withdrawTriangulation(); const id=triangulationTicket;
  try {
    if(operation!=="triangulate" && !bundle && !still && !distance) throw Error("Choose a supported geometry operation.");
    if(!inputFile) throw Error("Choose calibrated landmark observations.");
    if(distance && inputFile.size>16*1024*1024) throw Error("Distance evidence must be at most 16 MiB; no source was read.");
    if((!distance && inputFile.size>256*1024) || noiseFile?.size>256*1024) throw Error("Each geometry file must be at most 256 KiB; no source was read.");
    if(lensFile?.size>16*1024*1024) throw Error("Shared-lens evidence must be at most 16 MiB; no source was read.");
    if(sheetFile?.size>16*1024*1024) throw Error("Sheet-corner evidence must be at most 16 MiB; no source was read.");
    if(referenceScaleFile?.size>16*1024*1024) throw Error("Reference-size evidence must be at most 16 MiB; no source was read.");
    triangulationBusy=true; controls(); $("triangulationStatus").textContent="Reading the local calibrated observations…";
    const [input,noise,lensNoise,sheetNoise,referenceScaleNoise]=await Promise.all([readJsonFile(inputFile),readJsonFile(noiseFile),readJsonFile(lensFile),readJsonFile(sheetFile),readJsonFile(referenceScaleFile)]);
    if(id!==triangulationTicket) return;
    if(noiseFile && noise.length===0) throw Error("The selected click-noise file is empty; supply evidence or remove the file explicitly.");
    if(lensFile && lensNoise.length===0) throw Error("The selected lens-noise file is empty; supply evidence or remove the file explicitly.");
    if(sheetFile && sheetNoise.length===0) throw Error("The selected sheet-noise file is empty; supply evidence or remove the file explicitly.");
    if(referenceScaleFile && referenceScaleNoise.length===0) throw Error("The selected reference-scale file is empty; supply evidence or remove the file explicitly.");
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); triangulationWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==triangulationWorker || m.request!==triangulationTicket) return;
      if(m.type==="progress") {$("triangulationStatus").textContent=m.text; return;}
      stopTriangulation();
      if(m.type==="error") {$("triangulationError").textContent=m.message; $("triangulationStatus").textContent="Geometry calculation failed; no result published."; return;}
      try {publishTriangulation(m.report,input,noise,operation,iterations,lensNoise,sheetNoise,referenceScaleNoise);} catch(error) {
        withdrawTriangulation(); $("triangulationError").textContent=String(error.message || error);
        $("triangulationStatus").textContent="No geometry report published.";
      }
    };
    current.onerror=error=>{
      if(current!==triangulationWorker) return;
      withdrawTriangulation(); $("triangulationError").textContent=error.message;
      $("triangulationStatus").textContent="Geometry worker stopped; run the current observations again.";
    };
    current.postMessage({request:id,op:operation,input,noise,lensNoise,sheetNoise,referenceScaleNoise,iterations,source:inputFile.name});
  } catch(error) {
    if(id!==triangulationTicket) return;
    stopTriangulation(); $("triangulationError").textContent=String(error.message || error);
    $("triangulationStatus").textContent="No geometry report published.";
  }
}
function stopSection() {sectionWorker?.terminate(); sectionWorker=null; sectionBusy=false; controls();}
function withdrawSection(source=false) {
  ++sectionTicket; sectionRecords=null;
  if(workbenchTransfer?.kind==="section") workbenchTransfer.records=null;
  if(source) $("sectionConsent").checked=false;
  stopSection(); revoke(sectionUrls); $("sectionDownloads").replaceChildren();
  $("sectionResult").hidden=true; $("sectionReport").textContent=""; $("sectionError").textContent="";
  $("sectionSummary").textContent=""; $("sectionUncertainty").textContent=""; $("sectionNotes").textContent="";
}
function keepSectionSource(side) {
  if(busy || cameraBusy || sectionBusy || !photoRecords) return;
  sectionSources[side]={file:photoRecords,label:`Measured snapshot of ${activePhoto()?.name || "the current photo"}`};
  $(side==="width"?"sectionWidthFile":"sectionDepthFile").value="";
  withdrawSection(true);
  $("sectionStatus").textContent="Photo result retained. You may choose the next photo; review both sources before calculating.";
}
function sectionOptions() {
  const number=(id,optional=false)=>{
    const raw=$(id).value.trim();
    if(!raw && optional) return undefined;
    if(!raw || !Number.isFinite(Number(raw))) throw Error("Complete the active section settings with finite numbers.");
    return Number(raw);
  };
  const value={level:$("sectionLevel").value,same_wearer:$("sectionConsent").checked,clothing_mm:number("sectionClothing")};
  if($("sectionMode").value==="calibrate") {
    value.tape_girth_mm=number("sectionTape"); value.sigma_tape_mm=number("sectionTapeSigma");
  } else {
    value.k=number("sectionK",true); value.k_sigma=number("sectionKSigma",true);
    value.k_ratio=number("sectionRatio"); value.k_ratio_sigma=number("sectionRatioSigma");
  }
  return JSON.stringify(value);
}
async function runSection() {
  if(busy || cameraBusy || sectionBusy) return;
  withdrawSection(); const id=sectionTicket;
  const width=sectionSources.width?.file, depth=$("sectionCombined").checked?null:sectionSources.depth?.file;
  const calibrating=$("sectionMode").value==="calibrate";
  try {
    if(!width || (!$("sectionCombined").checked && !depth)) throw Error("Choose front-width and side-depth evidence first.");
    if(!$("sectionConsent").checked) throw Error("Review the sources and confirm the same wearer and matching anatomical levels.");
    if(width.size+(depth?.size || 0)>16*1024*1024) throw Error("Section source documents must total at most 16 MiB; no source was read.");
    const opts=sectionOptions();
    sectionBusy=true; controls(); $("sectionStatus").textContent="Reading the retained local photo evidence…";
    const [widthText,depthText]=await Promise.all([readJsonFile(width),readJsonFile(depth)]);
    if(id!==sectionTicket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); sectionWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==sectionWorker || m.request!==sectionTicket) return;
      if(m.type==="progress") {$("sectionStatus").textContent=m.text; return;}
      stopSection();
      if(m.type==="error") {$("sectionError").textContent=m.message; $("sectionStatus").textContent="Section calculation refused; no result published."; return;}
      try {
        const result=JSON.parse(m.report);
        if(calibrating) {
          $("sectionSummary").textContent=`${result.level} calibration: k = ${result.k_child} ± ${result.k_child_sigma} (1σ).`;
          $("sectionUncertainty").textContent=`For this wearer's other levels: k ratio ${result.k_ratio}, ratio σ ${result.k_ratio_sigma}. Enter both under Shape-factor assumptions. Transferring this calibration between levels remains uncertain.`;
          $("sectionNotes").textContent="This coefficient report is not another independent tape or photo measurement. It cannot be sent as girth evidence.";
        } else {
          if(result.schema!=="fabric-measurements/1" || !Array.isArray(result.records) || result.records.length!==1) throw Error("The section engine returned no ordinary girth record.");
          $("sectionSummary").textContent=`${result.level}: ${result.girth_mm} mm ± ${result.sigma_mm} mm (1σ), PHOTO_ESTIMATED.`;
          const terms=result.sigma_terms_mm;
          $("sectionUncertainty").textContent=`Uncertainty contributions (mm): front width ${terms.width}, side depth ${terms.depth}, section shape ${terms.k}. Clothing offset: ${result.clothing_mm_per_side} mm per side.`;
          $("sectionNotes").textContent=result.notes;
          sectionRecords=new Blob([m.report],{type:"application/json"});
        }
        $("sectionReport").textContent=m.report; $("sectionResult").hidden=false;
        link($("sectionDownloads"),m.report,calibrating?"section-calibration.json":"section-measurements.json","application/json",sectionUrls);
        link($("sectionDownloads"),widthText,"section-front-measurements.json","application/json",sectionUrls);
        if(depth) link($("sectionDownloads"),depthText,"section-side-measurements.json","application/json",sectionUrls);
        link($("sectionDownloads"),opts,"section-options.json","application/json",sectionUrls);
        $("sectionStatus").textContent=calibrating?"Section calibration available; retain the coefficients and their uncertainty.":"Photo-estimated girth available; review its uncertainty and original evidence before use.";
      } catch(error) {
        withdrawSection(); $("sectionError").textContent=String(error.message || error);
        $("sectionStatus").textContent="No section result published.";
      }
      controls();
    };
    current.onerror=error=>{
      if(current!==sectionWorker) return;
      withdrawSection(); $("sectionError").textContent=error.message;
      $("sectionStatus").textContent="Section worker stopped; calculate again from the retained sources.";
    };
    current.postMessage({request:id,op:"section",width:widthText,depth:depthText,options:opts});
  } catch(error) {
    if(id!==sectionTicket) return;
    stopSection(); $("sectionError").textContent=String(error.message || error);
    $("sectionStatus").textContent="No section result published.";
  }
}
async function loadOptions() {
  const file=$("optionsFile").files[0];
  if(!file || cameraBusy) return;
  withdraw(); const id=ticket;
  if(file.size>256*1024) {
    $("error").textContent="Options JSON exceeds 256 KiB; no source was read.";
    status("Settings file not loaded; current settings are unchanged."); return;
  }
  busy=true; controls(); status("Reading local measurement settings…");
  try {
    const text=await readJsonFile(file);
    if(id!==ticket) return;
    checkedOptions(text);
    // Do not reserialize: a valid Rust u64 seed need not be representable as a JavaScript number.
    importedOptions=text;
    if(ruler && ruler.options!==importedOptions) clearRuler();
    kill(); status("Settings loaded; review their assumptions for this photo, then measure again.");
  } catch(error) {
    if(id!==ticket) return;
    kill(); $("error").textContent=String(error.message || error);
    status("Settings file not loaded; current settings are unchanged.");
  }
}
async function loadPoints() {
  const file=$("pointFile").files[0];
  if(!file || !bitmap || scale?.ok!==true) return;
  pending=[]; withdraw(); const id=ticket; $("clickStatus").textContent="";
  if(file.size>256*1024) {
    $("error").textContent="Point JSON exceeds 256 KiB; no source was read.";
    status("Points file not loaded; existing pairs are unchanged."); return;
  }
  busy=true; controls(); status("Reading local point pairs…");
  try {
    const text=await readJsonFile(file);
    if(id!==ticket) return;
    checkedPointPairs(text);
    $("points").value=text;
    // Textareas normalize line endings; retain the original source until an actual point edit.
    pointSource={text,displayed:$("points").value};
    kill(); draw(); status("Points loaded; review them on this photo, then measure again.");
  } catch(error) {
    if(id!==ticket) return;
    kill(); $("error").textContent=String(error.message || error);
    status("Points file not loaded; existing pairs are unchanged.");
  }
}
function saveDraft() {
  if(busy || cameraBusy || !bitmap || scale?.ok!==true || pending.length || candidate) return;
  revoke(draftUrls); $("draftDownloads").replaceChildren();
  try {
    const points=pointText(), opts=options();
    checkedPointPairs(points); checkedOptions(opts);
    const text=JSON.stringify({schema:"ftx-photo-annotations/1",scale:$("scale").textContent,points,options:opts},null,2);
    if(new Blob([text]).size>32*1024*1024) throw Error("Annotation draft exceeds 32 MiB.");
    link($("draftDownloads"),text,"photo-annotations.json","application/json",draftUrls);
    status("Annotation draft ready to download; this saves work, not a measurement result.");
  } catch(error) {$("error").textContent=String(error.message || error); status("No annotation draft prepared.");}
}
async function loadDraft() {
  const file=$("draftFile").files[0];
  if(!file || cameraBusy || !bitmap || scale?.ok!==true) return;
  withdraw(); const id=ticket;
  if(file.size>32*1024*1024) {
    $("error").textContent="Annotation draft exceeds 32 MiB; no source was read.";
    status("Annotation draft not loaded; current work is unchanged."); return;
  }
  busy=true; controls(); status("Reading local annotation draft…");
  try {
    const text=await readJsonFile(file);
    if(id!==ticket) return;
    const draft=JSON.parse(text);
    if(!draft || draft.schema!=="ftx-photo-annotations/1" || Object.keys(draft).length!==4 ||
      ["scale","points","options"].some(key=>typeof draft[key]!=="string")) throw Error("Choose an ordinary photo-annotations.json draft.");
    if(draft.scale!==$("scale").textContent) throw Error("Draft belongs to a different analyzed photo, reference or calibration. Analyze its original sources first.");
    checkedPointPairs(draft.points); checkedOptions(draft.options);
    $("points").value=draft.points; pointSource={text:draft.points,displayed:$("points").value};
    importedOptions=draft.options; pending=[]; $("clickStatus").textContent="";
    if(ruler && ruler.options!==importedOptions) clearRuler();
    kill(); draw(); status("Annotation draft loaded; review its points and settings, then measure again.");
  } catch(error) {
    if(id!==ticket) return;
    kill(); $("error").textContent=String(error.message || error);
    status("Annotation draft not loaded; current work is unchanged.");
  }
}
function stopCamera() { cameraWorker?.terminate(); cameraWorker=null; cameraBusy=false; controls(); }
function withdrawCamera() {
  ++cameraTicket; stopCamera();
  if(generatedCalibration!==null) {generatedCalibration=null; withdraw(true);}
  cameraResult=null; revoke(cameraUrls); $("cameraDownloads").replaceChildren();
  $("cameraResult").hidden=true; $("cameraReport").textContent=""; $("cameraSummary").textContent="";
  $("cameraChecks").replaceChildren(); $("cameraProgress").textContent=""; $("cameraError").textContent="";
  controls();
}
function publishCamera(text, sources) {
  let exactFrames=true;
  const report=JSON.parse(text,(key,value,context)=>{
    if(key==="timestamp_us" && typeof value==="number" && !Number.isSafeInteger(value)) {
      if(typeof JSON.rawJSON==="function" && /^\d+$/.test(context?.source ?? "")) return JSON.rawJSON(context.source);
      exactFrames=false;
      return "see original report";
    }
    return value;
  });
  if(report.schema!=="ftx-camera-calibration/1" || !Array.isArray(report.flags) || !Array.isArray(report.checks)) {
    throw Error("The calibration engine did not return an ordinary retained camera report.");
  }
  const accepted=report.status==="ACCEPTED" && report.solution!=null && report.flags.length===0 &&
    (report.conditional_uncertainty===undefined || report.conditional_uncertainty.estimate!=null);
  cameraResult={text,accepted,lensId:report.input?.lens_id};
  $("cameraReport").textContent=text; $("cameraResult").hidden=false;
  const uncertainty=report.conditional_uncertainty?` Conditional intrinsic uncertainty: ${report.conditional_uncertainty.status}.`:
    report.uncertainty?" Conditional intrinsic covariance retained.":" No intrinsic uncertainty was estimated.";
  $("cameraSummary").textContent=`${report.status}: ${report.input?.lens_id || "unnamed lens"}, ${report.input?.image_model || "unknown model"}.`+
    uncertainty+" "+[...report.flags,...(report.advisories || []),...(report.conditional_uncertainty?.flags || [])].join(" ");
  for(const check of report.checks) {
    const corners=check.corners || [], fit=corners.filter(c=>c.partition==="fit").length;
    const residuals=corners.map(c=>c.error_px).filter(Number.isFinite), row=document.createElement("tr");
    const timestamp=check.frame?.timestamp_us;
    for(const value of [`${check.frame?.stream} @ ${timestamp?.rawJSON ?? timestamp} μs`,check.partition,
      `${fit} / ${corners.length-fit}`,residuals.length?Math.max(...residuals):"unavailable",check.failure || "—"]) {
      const cell=document.createElement("td"); cell.textContent=String(value); row.append(cell);
    }
    $("cameraChecks").append(row);
  }
  link($("cameraDownloads"),text,"camera-calibration.json","application/json",cameraUrls);
  link($("cameraDownloads"),sources.input,sources.mode==="images"?"camera-image-manifest.json":"camera-coordinate-input.json","application/json",cameraUrls);
  if(sources.mode==="images") {
    link($("cameraDownloads"),sources.sheet,"camera-sheet.json","application/json",cameraUrls);
    if(exactFrames) link($("cameraDownloads"),JSON.stringify(report.input,null,2),"camera-detected-coordinates.json","application/json",cameraUrls);
  }
  if(sources.noise) link($("cameraDownloads"),sources.noise,"camera-corner-noise.json","application/json",cameraUrls);
  $("cameraStatus").textContent=accepted?"Calibration accepted. Review every FIT/CHECK result, then use it for the measurement photo.":
    "Calibration or its requested uncertainty was not accepted. Diagnostics are available; no measurement calibration was activated.";
}
function calibrationImages() {
  const direct=Array.from($("cameraImages").files), directory=Array.from($("cameraDirectory").files);
  if(direct.length && directory.length) throw Error("Choose calibration photos or their directory.");
  const selected=directory.length?directory.filter(file=>/\.(png|jpe?g)$/i.test(file.name)):direct;
  if(!selected.length || selected.length>32) throw Error("Choose 1–32 declared calibration photos; no image was read.");
  return selected.map(file=>{
    if(file.size>64*1024*1024) throw Error(`Calibration image ${file.name} exceeds 64 MiB; no image was read.`);
    const id=directory.length?file.webkitRelativePath.slice(file.webkitRelativePath.indexOf("/")+1):file.name;
    if(!id) throw Error("A selected image has no relative filename.");
    return {id,file};
  });
}
function calibrationChanged() {
  withdrawCamera();
  $("cameraStatus").textContent="Acquisition changed; calibrate from the current declarations and images.";
}
function renderCalibrationViews() {
  cameraViewInputs=[];
  const container=$("cameraAuthorViews");
  container.replaceChildren();
  if(!$("cameraAuthor").checked || $("cameraMode").value!=="images") return;
  let images;
  try { images=calibrationImages(); }
  catch(error) {container.textContent=error.message;return;}
  for(const image of images) {
    const group=document.createElement("fieldset"),legend=document.createElement("legend");
    legend.textContent=image.id;group.append(legend);
    const time=document.createElement("input"),role=document.createElement("select");
    time.type="text";time.inputMode="numeric";time.maxLength=20;
    role.append(captureOption("","Choose role"),captureOption("fit","FIT — camera fitting"),captureOption("held_out","CHECK — independent view"));
    role.value="";
    for(const [input,label,event] of [[time,"Decoded timestamp (μs)","input"],[role,"View role","change"]]) {
      const wrapper=document.createElement("label");wrapper.textContent=label+" ";wrapper.append(input);group.append(wrapper);
      input.addEventListener(event,calibrationChanged);
    }
    container.append(group);cameraViewInputs.push({...image,time,role});
  }
}
function authoredCameraManifest(images) {
  const stream=captureText("cameraAuthorStream","the unchanged capture stream ID",256);
  const image_model=$("cameraAuthorModel").value;
  if(!["pinhole_zero_skew","brown5_zero_skew"].includes(image_model)) throw Error("Choose the image model used by these photographs.");
  const evidence=captureText("cameraAuthorEvidence","the lens model evidence");
  const model=image_model==="pinhole_zero_skew"?{pinhole_evidence:evidence}:{distortion_fit:{
    model_evidence:evidence,max_radius:captureNumber($("cameraAuthorRadius").value,"undistorted radius",0,10)}};
  if(model.distortion_fit?.max_radius===0) throw Error("The undistorted radius must be positive.");
  const image_size_px=["cameraAuthorWidth","cameraAuthorHeight"].map(id=>captureNumber($(id).value,"stored image dimension",16,1000000));
  if(!image_size_px.every(Number.isInteger)) throw Error("Enter stored image dimensions in whole pixels.");
  const rotation_cw_deg=captureNumber($("cameraAuthorRotation").value,"already-applied rotation");
  if(![0,90,180,270].includes(rotation_cw_deg)) throw Error("Choose a recorded image rotation.");
  const ids=captureText("cameraAuthorCorners","the held-out corner IDs").split(",").map(s=>s.trim());
  if(ids.some(s=>!/^\d+$/.test(s) || !Number.isSafeInteger(Number(s)))) throw Error("Enter nonnegative whole corner IDs separated by commas.");
  const held_out_corner_ids=ids.map(Number);
  if(ids.length<4 || new Set(held_out_corner_ids).size!==ids.length) throw Error("Predeclare at least four distinct CHECK corner IDs.");
  if(images.length!==cameraViewInputs.length) throw Error("Select the calibration photographs again to declare their views.");
  const seen=new Set(),paths=new Set();
  const views=images.map(({file,id},i)=>{
    const row=cameraViewInputs[i],t=row.time.value.trim(),partition=row.role.value;
    if(row.file!==file || row.id!==id || paths.has(id)) throw Error("Choose distinct calibration image paths and declare their views again.");
    paths.add(id);
    if(!/^(0|[1-9]\d{0,19})$/.test(t) || BigInt(t)>18446744073709551615n || seen.has(t)) {
      throw Error("Each view needs a distinct unsigned 64-bit decoded timestamp in microseconds.");
    }
    seen.add(t);
    if(!["fit","held_out"].includes(partition)) throw Error("Assign FIT or CHECK explicitly for "+id+".");
    const timestamp_us=Number.isSafeInteger(Number(t))?Number(t):JSON.rawJSON?.(t);
    if(timestamp_us===undefined) throw Error("This browser cannot encode this full-width timestamp exactly. Import the original manifest.");
    return {image:id,frame:{stream,timestamp_us},partition};
  });
  const fits=views.filter(view=>view.partition==="fit").length, minimum=model.distortion_fit?4:3;
  if(fits<minimum || fits===views.length) throw Error(`Assign at least ${minimum} FIT photographs and one independent CHECK photograph.`);
  return JSON.stringify({schema:"ftx-camera-calibration-images/1",image_model,lens_id:captureText("cameraAuthorLens","the lens and settings ID",256),
    ...model,reference_evidence:captureText("cameraAuthorReference","the board flatness and scale evidence"),
    image_size_px,rotation_cw_deg,held_out_corner_ids,views},null,2);
}
async function runCamera() {
  if(busy || cameraBusy) return;
  const mode=$("cameraMode").value, inputFile=$("cameraInput").files[0], noiseFile=$("cameraNoise").files[0];
  const sheetFile=mode==="images"?$("cameraSheet").files[0]:null;
  const authored=mode==="images" && $("cameraAuthor").checked;
  withdrawCamera(); const id=cameraTicket;
  try {
    if((!authored && !inputFile) || (mode==="images" && !sheetFile)) throw Error("Choose the original calibration input and, for images, its sheet description.");
    if((!authored && inputFile.size>16*1024*1024) || noiseFile?.size>16*1024*1024 || sheetFile?.size>256*1024) {
      throw Error("Calibration input/noise must be at most 16 MiB and sheet JSON at most 256 KiB. No source was read.");
    }
    const images=mode==="images"?calibrationImages():[];
    cameraBusy=true; controls(); $("cameraStatus").textContent="Reading the local calibration declarations…";
    const [input,sheet,noise]=await Promise.all([authored?authoredCameraManifest(images):readJsonFile(inputFile),readJsonFile(sheetFile),readJsonFile(noiseFile)]);
    if(id!==cameraTicket) return;
    const sources={mode,input,sheet,noise}, current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); cameraWorker=current;
    current.onmessage=({data:m})=>{
      if(current!==cameraWorker || m.request!==cameraTicket) return;
      if(m.type==="progress") {$("cameraStatus").textContent=m.text; return;}
      if(m.type==="calibration-view") {
        $("cameraProgress").textContent+=`${m.done}/${m.total} ${m.image}\n${JSON.stringify(m.diagnostics,null,2)}\n`;
        return;
      }
      stopCamera();
      if(m.type==="error") {$("cameraError").textContent=m.message; $("cameraStatus").textContent="Calibration failed; no measurement calibration was activated."; return;}
      try {publishCamera(m.report,sources);} catch(e) {withdrawCamera(); $("cameraError").textContent=String(e.message || e); $("cameraStatus").textContent="No calibration published.";}
      controls();
    };
    current.onerror=e=>{
      if(current!==cameraWorker) return;
      withdrawCamera(); $("cameraError").textContent=e.message; $("cameraStatus").textContent="Calibration worker stopped; run the current acquisition again.";
    };
    current.postMessage({request:id,op:mode==="images"?"calibrate-images":"calibrate-coordinates",input,sheet,noise,images});
  } catch(e) {
    if(id!==cameraTicket) return;
    stopCamera(); $("cameraError").textContent=String(e.message || e); $("cameraStatus").textContent="No calibration published.";
  }
}
async function run(op, sampleDefaults=false) {
  if(cameraBusy || (op==="measure" && $("measure").disabled)) return;
  const file=activePhoto(), points=op==="ruler"?rulerPoints():pointText(), opts=options(), paper=$("paper").value;
  const referenceMode=$("referenceMode").value, charuco=referenceMode==="charuco";
  const sheetFile=charuco?$("sheet").files[0]:null, calibrationFile=charuco?$("calibration").files[0]:null;
  const generated=charuco?generatedCalibration:null;
  const captureFields={};
  if(calibrationFile || generated) {
    captureFields.capture_lens_id=$("lensId").value;
    if($("rotation").value!=="") captureFields.rotation_cw_deg=Number($("rotation").value);
    if($("independence").value!=="") captureFields.independent_calibration_evidence=$("independence").value;
  }
  const capture=JSON.stringify(captureFields);
  withdraw(op==="analyze");
  if(op==="ruler" && !ruler) return;
  if(op==="measure" && $("rulerRequired").checked && !ruler?.passed) return;
  const id=ticket;
  if(!file) return;
  if(file.size>64*1024*1024) {$("error").textContent="Photo exceeds 64 MiB; no image was read."; return;}
  if(charuco && !sheetFile) {$("error").textContent="Choose the original ChArUco sheet description."; return;}
  if(sheetFile?.size>256*1024 || calibrationFile?.size>16*1024*1024) {
    $("error").textContent="Sheet JSON must be at most 256 KiB; retained calibration at most 16 MiB. No source was read."; return;
  }
  if(op==="ruler") {
    ruler.running=true;
    $("rulerStatus").textContent="Checking the reference marks…";
  }
  busy=true; controls(); status("Reading the local photo…");
  try {
    const [bytes,sheet,calibration]=await Promise.all([file.arrayBuffer(),readJsonFile(sheetFile),calibrationFile?readJsonFile(calibrationFile):Promise.resolve(generated?.text || "")]);
    if(id!==ticket) return;
    const current=new Worker(new URL("photo-worker.js",import.meta.url),{type:"module"}); worker=current;
    current.onmessage=async ({data:m})=>{
      if(current!==worker || m.request!==ticket) return;
      if(m.type==="progress") {status(m.text); return;}
      kill();
      if(m.type==="error") {$("error").textContent=m.message; status("No measurements published.");
        if(op==="ruler") {clearRuler(); controls(); $("rulerStatus").textContent=m.message;}
        if(file===examplePhoto) $("sampleReading").textContent=m.message;
        return;}
      try {
        if(ruler && m.scaleText!==$("scale").textContent) {
          withdraw(true); status("Photo or reference changed. Analyze again and repeat the check."); return;
        }
        if(op==="analyze") {
          const preview=new Blob([m.preview],{type:"image/png"}), decoded=await createImageBitmap(preview);
          if(id!==ticket) {decoded.close(); return;}
          bitmap=decoded; scale=m.scale; $("image").width=bitmap.width; $("image").height=bitmap.height;
          $("preview").hidden=false; $("scale").textContent=m.scaleText;
          const reference=scale.reference==="charuco" ? `ChArUco: ${scale.inliers ?? 0}/${scale.corners_detected ?? 0} accepted corners`
            : scale.paper;
          const lens=scale.lens_input ? (scale.intrinsic_uncertainty ? "Verified conditional lens uncertainty included. " : "Supplied lens applied; intrinsic uncertainty is not estimated. ") : "";
          $("summary").textContent=scale.ok ? `${reference}: ${scale.mm_per_px} mm/px. ${lens}${(scale.warnings||[]).join(" ")}`
            : `Reference rejected. ${(scale.warnings||[]).join(" ")}`;
          if(isSleeve(file,scale)) $("summary").textContent+=" Synthetic sleeve for practice only. Measurement export is disabled.";
          link($("sourceDownloads"),m.scaleText,"photo-scale.json","application/json",sourceUrls);
          link($("sourceDownloads"),m.preview,"oriented-photo.png","image/png",sourceUrls); draw();
          if(charuco) {
            link($("sourceDownloads"),sheet,"photo-sheet.json","application/json",sourceUrls);
            link($("sourceDownloads"),capture,"photo-capture.json","application/json",sourceUrls);
            if(calibration) link($("sourceDownloads"),calibration,"photo-calibration.json","application/json",sourceUrls);
          }
          status(!scale.ok ? "Reference rejected; no measurement calibration available." : stripReturn ?
            "Review the sheet. Use your strip ID and load, for example S0_FIT_2N_gauge and optionally S0_FIT_2N_width." :
            "Review the detected sheet, then choose point pairs.");
          if (sampleDefaults && scale.ok && file === examplePhoto) {
            $("name").value="chalk_span";
            $("points").value=JSON.stringify({chalk_span:[[879,245],[879,525]]});
            draw();
            if(!$("rulerRequired").checked) {controls(); return run("measure");}
          }
        } else if(op==="ruler") {
          finishRuler(m.report,points);
          draw();
        } else {
          const result=JSON.parse(m.report); $("report").textContent=m.report; $("result").hidden=false;
          const example=isSleeve(file,scale) || isSleeve(file,result.photo);
          $("measurementHeading").textContent=example?"Synthetic sleeve example":"Photo-estimated evidence";
          $("exampleNotice").hidden=!example; $("evidenceInstructions").hidden=example;
          if (example) {
            const span=result.records.find(row=>row.name==="chalk_span");
            if (span) $("sampleReading").textContent=`Measured ${Number(span.value_mm).toFixed(1)} mm · uncertainty σ ${Number(span.sigma_mm).toFixed(1)} mm`;
          }
          for(const r of result.records) {
            const row=document.createElement("tr");
            for(const value of [r.name,r.value_mm ?? r.value_deg,r.sigma_mm ?? r.sigma_deg,r.value_deg===undefined?"mm":"deg"]) {
              const td=document.createElement("td"); td.textContent=String(value); row.append(td);
            }
            $("values").append(row);
          }
          if(!example) {
            link($("downloads"),m.report,"photo-measurements.json","application/json",resultUrls);
            photoRecords=new Blob([m.report],{type:"application/json"});
          }
          link($("downloads"),points,"photo-points.json","application/json",resultUrls);
          link($("downloads"),opts,"photo-options.json","application/json",resultUrls);
          status(example?"Synthetic sleeve example. Choose your own photo for wearer measurements.":
            "Photo-estimated records available; review uncertainty before use.");
        }
      } catch(e) {if(id!==ticket)return; withdraw(); $("error").textContent=String(e.message||e); status("No measurements published.");}
      controls();
    };
    current.onerror=e=>{if(worker!==current)return; withdraw(); $("error").textContent=e.message; status("Worker stopped; analyze again.");};
    current.postMessage({request:id,op:op==="ruler"?"measure":op,bytes,paper,referenceMode,sheet,calibration,capture,points,options:opts},[bytes]);
  } catch(e) {if(id!==ticket)return; withdraw(); $("error").textContent=String(e.message||e); status("No measurements published.");}
}
$("analyze").onclick=()=>run("analyze"); $("measure").onclick=()=>run("measure");
$("rulerRequired").addEventListener("change",()=>{clearRuler(); withdraw(); status("Check preference changed. Measure again.");});
$("rulerSecond").addEventListener("change",controls);
$("rulerStart").onclick=startRuler;
$("rulerCancelMark").onclick=()=>{
  if($("rulerCancelMark").disabled) return;
  ruler.clicks.pop(); draw(); promptRuler();
};
$("rulerReset").onclick=()=>{clearRuler(); withdraw(); status("Known-length check cleared. Mark the reference again.");};
async function openSleeveSample() {
  withdraw(true);
  const opening=ticket;
  $("sampleReading").textContent="Detecting the A4 reference…";
  try {
    const response=await fetch(new URL("atelier-assets/photo-example-sleeve.jpg",import.meta.url));
    if(!response.ok) throw Error("The sleeve sample could not load.");
    const blob=await response.blob();
    if(opening!==ticket) return;
    examplePhoto=new File([blob],"synthetic-sleeve.jpg",{type:"image/jpeg"});
    $("photo").value=""; $("referenceMode").value="plain"; $("paper").value="a4";
    importedOptions=null;
    $("distance").value="1500"; $("depth").value="0"; $("click").value="1"; $("level").value="0.5"; $("bootstrap").value="200";
    await run("analyze",true);
  } catch(err) { if(opening===ticket) $("sampleReading").textContent=err.message; }
}
$("photoSample").onclick=openSleeveSample;
$("photo").addEventListener("change",()=>{examplePhoto=null; $("sampleReading").textContent="";});
$("pointFile").addEventListener("change",loadPoints);
$("draftFile").addEventListener("change",loadDraft); $("saveDraft").onclick=saveDraft;
$("optionsFile").addEventListener("change",loadOptions);
$("useFormOptions").onclick=()=>{importedOptions=null; withdraw(); status("Using form settings; review their assumptions and measure again.");};
$("cancel").onclick=()=>{withdraw(); status("Cancelled; no measurements published.");};
for(const id of ["photo","paper","referenceMode","sheet","calibration","rotation"]) $(id).addEventListener("change",()=>{if(id==="calibration")generatedCalibration=null; withdraw(true); status("Source changed; analyze the current photo.");});
for(const id of ["lensId","independence"]) $(id).addEventListener("input",()=>{withdraw(true); status("Capture evidence changed; analyze the current photo.");});
$("clearCalibration").onclick=()=>{generatedCalibration=null; $("calibration").value=""; $("lensId").value=""; $("rotation").value=""; $("independence").value=""; withdraw(true); status("Calibration removed; analyze the current photo.");};
$("cameraRun").onclick=runCamera;
$("bodyCaptureCatalogue").onclick=loadBodyCaptureCatalogue;
$("bodyCaptureRun").onclick=runBodyCapture;
$("bodyCaptureCancel").onclick=()=>{
  clearBodyCapture(); $("bodyCaptureStatus").textContent="Capture acquisition cancelled; no new draft published.";
};
$("bodyCaptureClear").onclick=()=>{
  clearBodyCapture(); $("bodyCaptureStatus").textContent="Generated capture draft cleared. Current source choices remain available for a new acquisition.";
};
$("bodyCaptureShapeAdd").onclick=()=>{
  if(bodyCaptureBusy || bodyCaptureOtherBusy() || !bodyCaptureCatalogue) return;
  const name=$("bodyCaptureShapeName").value, control=bodyCaptureCatalogue.catalogue.shapes.find(item=>item.name===name);
  if(!control || bodyCaptureRows.shapes.some(row=>row.name===name)) return;
  changeBodyCapture(); addCaptureControl("shapes",control); refreshCaptureNames();
};
$("bodyCaptureJointAdd").onclick=()=>{
  if(bodyCaptureBusy || bodyCaptureOtherBusy() || !bodyCaptureCatalogue || bodyCaptureRows.joints.length>=32) return;
  const name=$("bodyCaptureJointName").value, bone=bodyCaptureCatalogue.catalogue.joints.find(item=>item.name===name);
  if(!bone || bodyCaptureRows.joints.some(row=>row.name===name)) return;
  changeBodyCapture(); addCaptureControl("joints",{name,unit:"rad",lower:-Math.PI,upper:Math.PI}); refreshCaptureNames();
};
$("bodyCaptureMeasurementAdd").onclick=()=>{
  if(bodyCaptureBusy || bodyCaptureOtherBusy() || !bodyCaptureCatalogue || bodyCaptureRows.measurements.length>=32) return;
  const name=$("bodyCaptureMeasurementName").value;
  if(!bodyCaptureCatalogue.catalogue.measurements.includes(name) || bodyCaptureRows.measurements.some(row=>row.name===name)) return;
  changeBodyCapture(); addCaptureMeasurement(name); refreshCaptureNames();
};
for(const id of ["bodyCaptureShapeName","bodyCaptureJointName","bodyCaptureMeasurementName"]) $(id).addEventListener("change",controls);
for(const id of ["bodyCaptureLens","bodyCaptureReference","bodyCaptureOriginX","bodyCaptureOriginZ","bodyCaptureHeldOut",
  "bodyCaptureStationary","bodyCaptureAge","bodyCaptureGender","bodyCaptureScale","bodyCaptureEvidence"]) {
  $(id).addEventListener("input",changeBodyCapture);
}
$("bodyCaptureRotation").addEventListener("change",changeBodyCapture);
$("bodyCaptureRectify").addEventListener("change",changeBodyCapture);
$("bodyCaptureImages").addEventListener("change",()=>{changeBodyCapture();refreshCapturePhotoLenses();});
for(const id of ["bodyCaptureImages","bodyCaptureCalibration","bodyCaptureSheet"]) {
  if(id!=="bodyCaptureImages")$(id).addEventListener("change",changeBodyCapture);
  for(const event of ["click","cancel"]) $(id).addEventListener(event,()=>{
    const pending=bodyCaptureBusy; stopBodyCapture(); controls();
    if(pending) $("bodyCaptureStatus").textContent="Capture acquisition cancelled while choosing a source; prepare the current selection again.";
  });
}
$("bodyFitRun").onclick=()=>runBodyFit();
$("bodyTargetsLoad").onclick=()=>runBodyTargets();
$("bodyTargetsCancel").onclick=()=>{
  withdrawBodyTargets();
  $("bodyTargetsStatus").textContent="Target picker closed; unapplied definitions discarded. The current prepared input is unchanged.";
};
$("bodyFitOpen").onclick=()=>runBodyFit(true);
$("bodyFitReviewRun").onclick=runBodyReview;
$("bodyFitStartRun").onclick=runBodyStartReview;
$("bodyPointsLoad").onclick=()=>runBodyPoints();
$("bodyPointsApply").onclick=()=>runBodyPoints(true);
$("bodyMaskImport").onclick=runBodyMask;
for(const event of ["change","click","cancel"]) $("bodyMaskFile").addEventListener(event,changeBodyMask);
for(const id of ["bodyMaskFitRows","bodyMaskCheckRows","bodyMaskFitColumns","bodyMaskCheckColumns","bodyMaskSigma","bodyMaskEvidence"]) $(id).addEventListener("input",changeBodyMask);
$("bodyPointsFrame").addEventListener("change",()=>{
  if(bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  const index=Number($("bodyPointsFrame").value);
  if(!Number.isSafeInteger(index) || !bodyPointsView?.frames[index]) return;
  withdrawBodyPointsImage(); clearBodyMask(); bodyPointsSelected=index; renderBodyPoints();
});
$("bodyPointsTarget").addEventListener("change",renderBodyPointForm);
for(const id of ["bodyPointsX","bodyPointsY","bodyPointsSigma","bodyPointsPartition"]) $(id).addEventListener(id==="bodyPointsPartition"?"change":"input",editBodyPoint);
$("bodyPointsRemove").onclick=()=>{
  if(!bodyPointsView || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  const name=$("bodyPointsTarget").value, frame=bodyPointsDraft[bodyPointsSelected];
  frame.keypoints=frame.keypoints.filter(point=>point.name!==name); pendingBodyPoints(); renderBodyPointForm();
};
$("bodyPointsCancel").onclick=()=>{
  stopBodyPoints(); stopBodySilhouetteDrawing(); bodyPointsPending=false; bodyPointsDraft=bodyPointsView?copyBodyPoints(bodyPointsView.frames):[];
  $("bodyPointsError").textContent=""; renderBodyPoints(); bodyPointsDownload();
  $("bodyPointsStatus").textContent="Loading or pending observations cancelled; the last applied input is unchanged.";
};
$("bodyPointsReset").onclick=resetBodyInput;
$("bodyPointsImageRun").onclick=runBodyPointsImage;
$("bodyPointsImageClear").onclick=()=>withdrawBodyPointsImage();
for(const event of ["change","click","cancel"]) $("bodyPointsImage").addEventListener(event,()=>withdrawBodyPointsImage(false));
$("bodySilhouetteLine").addEventListener("change",()=>{
  const frame=bodyPointsDraft[bodyPointsSelected],index=Number($("bodySilhouetteLine").value);
  if(!frame?.silhouette?.lines[index] || !Number.isSafeInteger(index) || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  stopBodySilhouetteDrawing();frame.silhouette_selected=index;renderBodySilhouette();
});
$("bodySilhouetteAdd").onclick=()=>{
  const frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected];
  if(!frame || source?.silhouette_editable!==true || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || (frame.silhouette?.lines.length ?? 0)>=64) return;
  frame.silhouette ??= {evidence:"",lines:[]};
  frame.silhouette_selected=frame.silhouette.lines.length;
  frame.silhouette.lines.push({axis:"",at_px:"",sigma_px:"",partition:"",intervals_text:"",background:false});
  frame.silhouette_changed=true;stopBodySilhouetteDrawing();pendingBodyPoints();renderBodySilhouette();
};
for(const id of ["bodySilhouetteRemove","bodySilhouetteClear"]) $(id).onclick=()=>{
  const frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected];
  if(!frame?.silhouette || source?.silhouette_editable!==true || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  if(id==="bodySilhouetteClear") frame.silhouette=null;
  else {
    frame.silhouette.lines.splice(frame.silhouette_selected,1);
    if(!frame.silhouette.lines.length) frame.silhouette=null;
  }
  frame.silhouette_selected=0;frame.silhouette_changed=true;stopBodySilhouetteDrawing();pendingBodyPoints();renderBodySilhouette();
};
for(const id of ["bodySilhouetteAxis","bodySilhouetteAt","bodySilhouetteSigma","bodySilhouettePartition","bodySilhouetteIntervals","bodySilhouetteBackground","bodySilhouetteEvidence"]) {
  $(id).addEventListener(["bodySilhouetteAxis","bodySilhouettePartition","bodySilhouetteBackground"].includes(id)?"change":"input",editBodySilhouette);
}
$("bodySilhouettePick").onclick=()=>{
  const frame=bodyPointsDraft[bodyPointsSelected],source=bodyPointsView?.frames[bodyPointsSelected],line=frame?.silhouette?.lines[frame.silhouette_selected];
  if(!line || line.background || !bodyPointsBitmap || source?.silhouette_editable!==true || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending) return;
  try {
    if(!["horizontal","vertical"].includes(line.axis)) throw Error("Choose a silhouette slice axis before picking endpoints.");
    bodySilhouetteNumber(line.at_px,0,source.image_size_px[line.axis==="horizontal"?1:0]-1,"silhouette fixed coordinate");
    if(line.intervals_text.trim() && bodySilhouetteIntervals(line,source).length>=8) throw Error("This slice already has eight intervals.");
    pendingBodyPoints();bodySilhouetteDrawing={frame:bodyPointsSelected,line:frame.silhouette_selected,start:null};
    $("bodySilhouettePickStatus").textContent="Click the lower then the higher foreground endpoint. Clicks are projected onto the declared "+line.axis+" slice at "+line.at_px+" px.";controls();drawBodyPoints();
  } catch(error) {$("bodyPointsError").textContent=String(error.message || error);}
};
$("bodySilhouettePickCancel").onclick=()=>{stopBodySilhouetteDrawing();controls();drawBodyPoints();};
$("bodyPointsCanvas").addEventListener("click",event=>{
  if(!bodyPointsBitmap || !bodyPointsView || bodyPointsBusy || bodyFitBusy || bodyStartsBusy || bodyStartsPending || !bodySilhouetteDrawing && !$("bodyPointsTarget").value) return;
  const frame=bodyPointsView.frames[bodyPointsSelected], rect=$("bodyPointsCanvas").getBoundingClientRect();
  const x=(event.clientX-rect.left)*frame.image_size_px[0]/rect.width-.5, y=(event.clientY-rect.top)*frame.image_size_px[1]/rect.height-.5;
  if(!Number.isFinite(x) || !Number.isFinite(y) || x<0 || y<0 || x>frame.image_size_px[0]-1 || y>frame.image_size_px[1]-1) {
    $("bodyPointsError").textContent="Choose a pixel center inside the stored image; coordinates are never clamped.";return;
  }
  if(bodySilhouetteDrawing) {
    try {pickBodySilhouette(x,y);} catch(error) {$("bodyPointsError").textContent=String(error.message || error);}
    return;
  }
  $("bodyPointsX").value=String(x); $("bodyPointsY").value=String(y); editBodyPoint();
});
$("bodyStartsLoad").onclick=()=>runBodyStarts();
$("bodyStartsApply").onclick=()=>runBodyStarts(true);
$("bodyStartsSelect").addEventListener("change",()=>{
  if(bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
  const index=Number($("bodyStartsSelect").value);
  if(!Number.isSafeInteger(index) || !bodyStartsDraft[index]) return;
  bodyStartsSelected=index; renderBodyStarts();
});
$("bodyStartsAdd").onclick=()=>{
  if(!bodyStartsView || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending || bodyStartsDraft.length>=4) return;
  bodyStartsDraft.push({shape:bodyStartsView.shape.map(()=>""),
    poses:bodyStartsView.frames.map(frame=>({frame_index:frame.frame_index,
      values:bodyStartsView.pose.map(parameter=>{
        const fixedDraft=bodyStartsFixedDraft[frame.frame_index];
        if(Object.hasOwn(fixedDraft?.values ?? {},parameter.name)) {
          const fixed=validFixedNumber(fixedDraft.values[parameter.name],parameter);
          return fixed!==null?fixed:"";
        }
        return "";
      })}))});
  bodyStartsSelected=bodyStartsDraft.length-1; pendingBodyStarts(); renderBodyStarts();
};
$("bodyStartsCopy").onclick=()=>{
  if(bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending || !bodyStartsDraft[bodyStartsSelected] || bodyStartsDraft.length>=4) return;
  bodyStartsDraft.push(copyBodyStarts([bodyStartsDraft[bodyStartsSelected]])[0]);
  bodyStartsSelected=bodyStartsDraft.length-1; pendingBodyStarts(); renderBodyStarts();
};
$("bodyStartsRemove").onclick=()=>{
  if(bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending || !bodyStartsDraft[bodyStartsSelected]) return;
  bodyStartsDraft.splice(bodyStartsSelected,1); pendingBodyStarts(); renderBodyStarts();
};
$("bodyStartsMidpoint").onclick=()=>{
  if(bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending || !bodyStartsDraft[bodyStartsSelected]) return;
  const current=bodyStartsDraft[bodyStartsSelected];
  const middle=(parameters,fixedDraft,existing)=>parameters.map((p,index)=>{
    if(Object.hasOwn(fixedDraft?.values ?? {},p.name)) {
      const fixed=validFixedNumber(fixedDraft.values[p.name],p);
      return fixed!==null?fixed:(existing?.[index] ?? "");
    }
    return p.lower/2+p.upper/2;
  });
  bodyStartsDraft[bodyStartsSelected]={shape:middle(bodyStartsView.shape,null,current.shape),
    poses:bodyStartsView.frames.map(frame=>({frame_index:frame.frame_index,
      values:middle(bodyStartsView.pose,bodyStartsFixedDraft[frame.frame_index],current.poses.find(p=>p.frame_index===frame.frame_index)?.values)}))};
  pendingBodyStarts(); renderBodyStarts();
};
$("bodyStartsReconcile").onclick=()=>{
  if(!bodyStartsView || !bodyStartsDraft.length || bodyStartsBusy || bodyFitBusy || bodyPointsBusy || bodyPointsPending) return;
  const parsed=[];
  for(const frame of bodyStartsView.frames) {
    const draft=bodyStartsFixedDraft[frame.frame_index];
    const entries=[];
    for(const [paramIndex,parameter] of bodyStartsView.pose.entries()) {
      if(!Object.hasOwn(draft?.values ?? {},parameter.name)) continue;
      const fixed=validFixedNumber(draft.values[parameter.name],parameter);
      if(fixed===null) {
        $("bodyStartsError").textContent=`Enter a finite fixed ${parameter.name} for Frame ${frame.frame_index+1} strictly between ${parameter.lower} and ${parameter.upper} before reconciling starts.`;
        return;
      }
      entries.push([paramIndex,fixed]);
    }
    parsed.push([frame.frame_index,entries]);
  }
  for(const start of bodyStartsDraft) {
    for(const [frameIndex,entries] of parsed) {
      const pose=start.poses.find(p=>p.frame_index===frameIndex);
      for(const [paramIndex,fixed] of entries) pose.values[paramIndex]=fixed;
    }
  }
  pendingBodyStarts(); renderBodyStarts();
  $("bodyStartsStatus").textContent=`Reconciled all ${bodyStartsDraft.length} starts to the prescribed fixed pose values; free coordinates are unchanged. Check and apply when ready.`;
};
$("bodyStartsCancel").onclick=()=>{
  stopBodyStarts(); bodyStartsPending=false;
  bodyStartsDraft=bodyStartsView?copyBodyStarts(bodyStartsView.starts):[];
  bodyStartsFixedDraft=bodyStartsView?copyBodyFixedPoses(bodyStartsView.frames):[];
  $("bodyStartsError").textContent=""; renderBodyStarts(); bodyStartsDownload();
  $("bodyStartsStatus").textContent="Loading or pending edits cancelled; the last checked input is unchanged.";
  $("bodyFitStatus").textContent="Pending start edits cancelled. Preview or fit the last checked input again.";
};
$("bodyStartsReset").onclick=()=>{
  resetBodyInput();
  $("bodyStartsStatus").textContent="Original selected input restored; all edited values and previous results withdrawn.";
  $("bodyFitStatus").textContent="Original selected input restored. Preview or fit its declared starts again.";
};
for(const id of ["bodyFitStartIndex","bodyFitStartFrame"]) $(id).addEventListener("input",()=>{
  withdrawBodyReview(); $("bodyFitReviewHeading").textContent="Declared initialization — no fitted body";
  $("bodyFitReviewStatus").textContent="Initialization selection changed; preview the chosen declared start and frame.";
});
$("bodyFitReviewCancel").onclick=()=>{withdrawBodyReview();$("bodyFitReviewStatus").textContent="Frame review cancelled; existing fit results are unchanged.";};
$("bodyFitReviewFrame").addEventListener("change",()=>{withdrawBodyReview();$("bodyFitReviewHeading").textContent="Inspect an accepted frame";$("bodyFitReviewStatus").textContent="Frame changed; inspect the selected accepted pose.";});
$("bodyFitReviewMesh").addEventListener("change",drawBodyReview);
$("bodyFitReviewImage").addEventListener("change",()=>{
  withdrawBodyReviewImage(false);
  if($("bodyFitReviewImage").files.length) $("bodyFitReviewImageStatus").textContent="Original photograph selected; verify it before displaying.";
});
$("bodyFitReviewImageRun").onclick=runBodyReviewImage;
$("bodyFitReviewImageClear").onclick=()=>{withdrawBodyReviewImage();$("bodyFitReviewImageStatus").textContent=isStartReview()?
  "Photograph cleared; the declared start and fit inputs are unchanged.":"Photograph cleared; the frame review and accepted fit are unchanged.";};
function sendBodyFit(knit) {
  if(bodyCaptureBusy || bodyFitBusy || !bodyFitSources) return;
  const notify=text=>{$("bodyFitStatus").textContent=text;};
  if(new URL(import.meta.url).origin==="null") {
    notify("Open the local HTTP workbench to transfer this body, or use the original downloads.");return;
  }
  if(bodyFitSources.fit.size>16*1024*1024) {
    notify("This report exceeds the workbench's 16 MiB limit. Keep the original diagnostic download.");return;
  }
  if(bodyFitTransfer && !bodyFitTransfer.target.closed) {
    notify("A body handoff is still opening. Finish or close that Workbench tab first.");return;
  }
  const token=Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,"0")).join("");
  const url=new URL(knit?"knit.html":"index.html",import.meta.url);url.searchParams.set("bodyFitImport",token);
  const target=window.open(url.href,"_blank");
  if(!target) {notify("Workbench popup blocked. Download the fit report and choose it with the same model there.");return;}
  bodyFitTransfer={target,token,sources:bodyFitSources};
  notify(knit?"Knitting opened. Confirm the wearer there before drafting, draping or extracting a shell.":
    "Workbench opened with the accepted body. Choose garment and measurement evidence there, then confirm the wearer.");
}
$("bodyFitWorkbench").onclick=()=>sendBodyFit(false);
$("bodyFitKnit").onclick=()=>sendBodyFit(true);
$("bodyFitCancel").onclick=()=>{withdrawBodyFit(); $("bodyFitStatus").textContent="Body fit or saved-fit loading cancelled; no report published.";};
for(const id of ["bodyFitInput","bodyFitModel","bodyFitSaved"]) for(const event of ["change","click","cancel"]) {
  $(id).addEventListener(event,()=>{
    stopBodyCapture();
    if(event==="change" && id!=="bodyFitSaved") clearBodyCapture(id==="bodyFitModel");
    withdrawBodyTargets();
    if(id!=="bodyFitSaved") {
      if(event==="change") {bodyPreparedSource=null;withdrawBodyStarts();withdrawBodyPoints();}
      else if(bodyStartsView) {
        pendingBodyStarts();
        $("bodyStartsStatus").textContent="Starting values retained while choosing a source. Apply them or cancel pending edits before previewing or fitting.";
      } else stopBodyStarts();
      if(event!=="change") {
        if(bodyPointsView) pendingBodyPoints(); else stopBodyPoints();
        withdrawBodyPointsImage();
      }
    }
    withdrawBodyFit(); $("bodyFitStatus").textContent=bodyStartsPending || bodyPointsPending?
      "Authored values retained; apply or cancel pending edits before previewing or fitting.":
      "Review the selected model, then fit the observations or open the saved accepted report.";
  });
}
for(const id of ["bodyFitIterations","bodyFitEvaluations"]) $(id).addEventListener("input",()=>{
  withdrawBodyFit(); $("bodyFitStatus").textContent="Work limit changed; run the current observations again.";
});
$("triangulationRun").onclick=runTriangulation;
$("geometryOperation").addEventListener("change",()=>{
  if($("geometryOperation").value!=="triangulate") {
    $("triangulationNoise").value=""; $("triangulationLensNoise").value=""; $("triangulationSheetNoise").value=""; $("triangulationReferenceScaleNoise").value="";
  }
  withdrawTriangulation(); $("triangulationStatus").textContent="Geometry operation changed; select the matching input and run again.";
});
$("bundleIterations").addEventListener("input",()=>{
  withdrawTriangulation(); $("triangulationStatus").textContent="Refinement limit changed; run the current input again.";
});
$("triangulationCancel").onclick=()=>{withdrawTriangulation(); $("triangulationStatus").textContent="Geometry calculation cancelled; no result published.";};
$("triangulationClearNoise").onclick=()=>{
  $("triangulationNoise").value=""; withdrawTriangulation();
  $("triangulationStatus").textContent="Click-noise evidence removed; run the current observations again.";
};
$("triangulationClearLensNoise").onclick=()=>{
  $("triangulationLensNoise").value=""; withdrawTriangulation();
  $("triangulationStatus").textContent="Shared-lens evidence removed; run the current observations again.";
};
$("triangulationClearSheetNoise").onclick=()=>{
  $("triangulationSheetNoise").value=""; withdrawTriangulation();
  $("triangulationStatus").textContent="Sheet-corner evidence removed; run the current observations again.";
};
$("triangulationClearReferenceScaleNoise").onclick=()=>{
  $("triangulationReferenceScaleNoise").value=""; withdrawTriangulation();
  $("triangulationStatus").textContent="Reference-size evidence removed; run the current observations again.";
};
for(const id of ["triangulationInput","triangulationNoise","triangulationLensNoise","triangulationSheetNoise","triangulationReferenceScaleNoise"]) $(id).addEventListener("change",()=>{
  withdrawTriangulation(); $("triangulationStatus").textContent="Triangulation source changed; run the current observations again.";
});
$("cameraCancel").onclick=()=>{withdrawCamera(); $("cameraStatus").textContent="Calibration cancelled; no result published.";};
$("cameraClearNoise").onclick=()=>{$("cameraNoise").value=""; withdrawCamera(); $("cameraStatus").textContent="Separate noise declaration removed; calibrate from the current input.";};
$("cameraUse").onclick=()=>{
  if(cameraResult?.accepted!==true || busy || cameraBusy) return;
  generatedCalibration=cameraResult; $("calibration").value=""; $("referenceMode").value="charuco";
  withdraw(true); status("Generated calibration selected. Assert this photo's capture settings and analyze it.");
};
$("sectionRun").onclick=runSection;
$("sectionCancel").onclick=()=>{withdrawSection(); $("sectionStatus").textContent="Section calculation cancelled; retained sources remain available.";};
$("sectionKeepWidth").onclick=()=>keepSectionSource("width");
$("sectionKeepDepth").onclick=()=>keepSectionSource("depth");
$("sectionClear").onclick=()=>{
  sectionSources.width=null; sectionSources.depth=null;
  $("sectionWidthFile").value=""; $("sectionDepthFile").value="";
  withdrawSection(true); $("sectionStatus").textContent="Retained section sources cleared.";
};
for(const [id,side] of [["sectionWidthFile","width"],["sectionDepthFile","depth"]]) {
  $(id).addEventListener("change",()=>{
    const file=$(id).files[0]; sectionSources[side]=file?{file,label:file.name}:null;
    withdrawSection(true); $("sectionStatus").textContent="Section source changed. Review both views and confirm the wearer again.";
  });
}
for(const id of ["sectionCombined","sectionLevel","sectionMode","sectionConsent"]) {
  $(id).addEventListener("change",()=>{
    withdrawSection(id==="sectionCombined");
    $("sectionStatus").textContent="Section settings changed; review the sources and calculate again.";
  });
}
for(const id of ["sectionClothing","sectionK","sectionKSigma","sectionRatio","sectionRatioSigma","sectionTape","sectionTapeSigma"]) {
  $(id).addEventListener("input",()=>{withdrawSection(); $("sectionStatus").textContent="Section assumptions changed; calculate again.";});
}
for(const id of ["cameraMode","cameraAuthor","cameraInput","cameraSheet","cameraImages","cameraDirectory","cameraNoise"]) {
  $(id).addEventListener("change",()=>{
    if(id==="cameraImages" && $(id).files.length) $("cameraDirectory").value="";
    if(id==="cameraDirectory" && $(id).files.length) $("cameraImages").value="";
    if(["cameraMode","cameraAuthor","cameraImages","cameraDirectory"].includes(id)) renderCalibrationViews();
    calibrationChanged();
  });
}
for(const id of ["cameraAuthorLens","cameraAuthorStream","cameraAuthorWidth","cameraAuthorHeight","cameraAuthorRadius",
  "cameraAuthorEvidence","cameraAuthorReference","cameraAuthorCorners"]) $(id).addEventListener("input",calibrationChanged);
for(const id of ["cameraAuthorModel","cameraAuthorRotation"]) $(id).addEventListener("change",calibrationChanged);
for(const id of ["distance","depth","click","level","bootstrap","points"]) $(id).addEventListener("input",()=>{
  if(id==="points") {pointSource=null; pending=[]; $("clickStatus").textContent="";}
  withdraw(); draw(); status("Inputs changed; measure again.");
});
$("name").addEventListener("input",()=>{pending=[]; $("clickStatus").textContent=""; withdraw(); draw(); status("Review the named pair, then measure again.");});
$("clearPoints").onclick=()=>{pointSource=null; $("points").value="{}"; pending=[]; withdraw(); draw(); $("clickStatus").textContent="All points cleared."; status("All points cleared; choose landmarks for a new pair.");};
$("cancelPoint").onclick=()=>{
  if(!pending.length) return;
  pending=[]; withdraw(); draw(); $("clickStatus").textContent="First click cancelled. Saved pairs are unchanged.";
  status("First click cancelled; review saved pairs and measure again.");
};
$("removePair").onclick=()=>{
  const name=$("name").value.trim();
  if(!name) return;
  try {
    const pairs=pointPairs();
    if(!Object.hasOwn(pairs,name)) return;
    delete pairs[name]; pointSource=null; $("points").value=JSON.stringify(pairs,null,2); pending=[];
    withdraw(); draw(); $("clickStatus").textContent=`Removed ${name}. Other point pairs are unchanged.`;
    status("Point pair removed; review the remaining pairs and measure again.");
  } catch(error) {$("error").textContent=error.message;}
};
function canvasPoint(canvas,e) {
  const box=canvas.getBoundingClientRect();
  return [(e.clientX-box.left)*canvas.width/box.width-.5,(e.clientY-box.top)*canvas.height/box.height-.5];
}
// The centre cell of the odd-sized crop is one original pixel. Never sample the annotated canvas.
const zoom=$("pointZoom"), picker=$("pointPicker");
function previewPoint(x,y) {
  if(!Number.isInteger(x) || !Number.isInteger(y) || x<0 || y<0 || x>=bitmap.width || y>=bitmap.height) {
    if(candidate) $("pointPosition").textContent=`Photo edge · X ${candidate[0]} · Y ${candidate[1]} px`;
    return;
  }
  candidate=[x,y];
  const c=zoom.getContext("2d");
  c.clearRect(0,0,zoom.width,zoom.height);
  c.drawImage(bitmap,(zoom.width-1)/2-x,(zoom.height-1)/2-y);
  $("pointPosition").textContent=`X ${x}   ·   Y ${y} px`;
}
function closePicker() {
  candidate=null;
  picker.close();
  zoom.getContext("2d").clearRect(0,0,zoom.width,zoom.height);
}
function movePoint(dx,dy) {
  if(candidate) previewPoint(candidate[0]+dx,candidate[1]+dy);
}
zoom.onclick=e=>{
  const [x,y]=canvasPoint(zoom,e).map(Math.round);
  movePoint(x-(zoom.width-1)/2,y-(zoom.height-1)/2);
};
const steps={Left:[-1,0],Right:[1,0],Up:[0,-1],Down:[0,1]};
for(const [dir,step] of Object.entries(steps)) $("point"+dir).onclick=()=>movePoint(...step);
picker.onkeydown=e=>{
  if(e.altKey || e.ctrlKey || e.metaKey) return;
  if(e.key==="Enter" && e.target===zoom) {
    e.preventDefault(); $("usePoint").click();
  } else if(e.key.startsWith("Arrow") && Object.hasOwn(steps,e.key.slice(5))) {
    e.preventDefault(); movePoint(...steps[e.key.slice(5)].map(v=>v*(e.shiftKey?10:1)));
  }
};
picker.oncancel=e=>{e.preventDefault(); $("discardPoint").click();};
$("discardPoint").onclick=()=>{
  closePicker(); controls();
  status(pickingRuler()?$("rulerStatus").textContent:"Point discarded. Saved pairs are unchanged. Measure again to refresh results.");
};
$("usePoint").onclick=()=>{
  if(!candidate || busy || cameraBusy || sectionBusy) return;
  const point=candidate;
  closePicker(); controls();
  return placePoint(point);
};
$("image").onclick=e=>{
  if(!bitmap || scale?.ok!==true || busy || cameraBusy || sectionBusy || candidate) return;
  const point=canvasPoint($("image"),e);
  if(!$("finePlacement").checked) return placePoint(point);
  const name=$("name").value.trim();
  if(!pickingRuler() && !name) {$("error").textContent="Choose a measurement name first."; return;}
  withdraw();
  previewPoint(...point.map(Math.round));
  if(!candidate) return;
  $("pointTarget").textContent=pickingRuler()?
    `${rulerLabel()} · mark ${1+ruler.clicks.length%2}`:
    `${name} · point ${pending.length+1} of 2`;
  picker.showModal(); controls();
};
function placePoint(point) {
  const name=$("name").value.trim();
  if(point.some((v,i)=>!Number.isFinite(v)||v<0||v>[bitmap.width,bitmap.height][i]-1)) return;
  if(pickingRuler()) {
    const clicks=ruler.clicks;
    if(clicks.length%2) {
      const first=clicks.at(-1), same=(a,b)=>a[0]===b[0] && a[1]===b[1];
      if(same(first,point)) {
        $("rulerStatus").textContent=rulerLabel()+". Choose a different second mark."; return;
      }
      // Repeats of one span may coincide. B must not reuse A, even in reverse.
      if(clicks.length>2*ruler.repeats) {
        for(let i=0;i<2*ruler.repeats;i+=2) {
          if((same(first,clicks[i]) && same(point,clicks[i+1])) || (same(first,clicks[i+1]) && same(point,clicks[i]))) {
            $("rulerStatus").textContent=rulerLabel()+". These marks repeat span A. Choose a separate span."; return;
          }
        }
      }
    }
    clicks.push(point); draw();
    if(!pickingRuler()) return run("ruler");
    promptRuler(); return;
  }
  if(!name) {$("error").textContent="Choose a measurement name first."; return;}
  withdraw(); pending.push(point);
  if(pending.length===2) {
    try {
      const pairs=checkedPointPairs(pointText());
      const previous=Object.hasOwn(pairs,name)?pairs[name]:undefined;
      // The view, definition and depth offset belong to the measurement, even when both clicks change.
      const replacement=previous && !Array.isArray(previous)?{...previous,points:pending}:pending;
      $("points").value=JSON.stringify({...pairs,[name]:replacement},null,2);
      pointSource=null; pending=[];
    } catch(error) {
      pending=[]; $("error").textContent=error.message;
      $("clickStatus").textContent="Saved pairs are unchanged.";
      status("Could not save this pair. Correct the point JSON and try again."); draw(); controls(); return;
    }
  }
  $("clickStatus").textContent=pending.length?"First point selected; click the second.":"Pair added. Review its name and coordinates.";
  status(pending.length?"First point selected; click the second.":"Point pairs changed; measure again."); draw(); controls();
}
function openWorkbench(records,kind,notify,filename) {
  if(busy || cameraBusy || sectionBusy || !records) return;
  if(workbenchTransfer && !workbenchTransfer.target.closed) {
    notify("A Workbench handoff is still opening. Finish or close that tab before opening another.");return;
  }
  const token=Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,"0")).join("");
  const url=new URL("index.html",import.meta.url);url.searchParams.set("photoImport",token);
  const target=window.open(url.href,"_blank");
  if(!target) {notify(`Workbench popup blocked. Download ${filename} and add it there instead.`);return;}
  workbenchTransfer={target,token,records,kind};
  notify("Workbench opened. Choose primary measurements and confirm the same wearer before checking.");
}
function returnMaterials(records,kind,notify) {
  if(busy || cameraBusy || sectionBusy || !records || !materialsTarget || (stripReturn && kind!=="photo")) return;
  if(materialsTarget.closed) {notify("Material Workbench closed. Download the records instead.");return;}
  if(workbenchTransfer && !workbenchTransfer.target.closed) {notify("Finish the pending Workbench handoff first.");return;}
  workbenchTransfer={target:materialsTarget,token:materialsToken,records,kind};
  materialsTarget.postMessage({type:"ftx-photo-records-offer",token:materialsToken},materialsOrigin);
  notify("Returning current photo records to Material Workbench…");
}
const sectionStatus=text=>{$("sectionStatus").textContent=text;};
$("openWorkbench").onclick=()=>openWorkbench(photoRecords,"photo",status,"photo-measurements.json");
$("sectionWorkbench").onclick=()=>openWorkbench(sectionRecords,"section",sectionStatus,"section-measurements.json");
$("returnMaterials").onclick=()=>returnMaterials(photoRecords,"photo",status);
$("sectionMaterials").onclick=()=>returnMaterials(sectionRecords,"section",sectionStatus);
window.addEventListener("message",event=>{
  const m=event.data;
  if(bodyTargetsView && !bodyTargetsBusy && event.origin==="null" && event.source===$("bodyTargetsFrame").contentWindow &&
      m?.token===bodyTargetsToken && ["ftx-body-target-dirty","ftx-body-target-apply"].includes(m.type)) {
    withdrawBodyFit();
    if(m.type==="ftx-body-target-dirty") {
      $("bodyTargetsStatus").textContent="Target definitions changed in the picker. Use its return button to apply them, or close it to discard them.";
    } else {
      const a=m.annotations;
      if(!a || a.schema!=="ftx-body-targets/1" || a.source_input!=="" || a.source_input_sha256!==bodyTargetsView.input_sha256 ||
          a.model_sha256!==bodyTargetsView.model_sha256 || !a.keypoints || typeof a.keypoints!=="object" || Array.isArray(a.keypoints)) {
        $("bodyTargetsError").textContent="Target definitions do not match the current input and model. Reopen the picker.";
      } else return runBodyTargets(a);
    }
    return;
  }
  const bodyTransfer=bodyFitTransfer;
  if(bodyTransfer && event.origin===new URL(import.meta.url).origin && event.source===bodyTransfer.target &&
      m?.type==="ftx-body-fit-sources-ready" && m.token===bodyTransfer.token) {
    bodyTransfer.target.postMessage(bodyTransfer.sources?
      {type:"ftx-body-fit-sources",token:bodyTransfer.token,...bodyTransfer.sources}:
      {type:"ftx-body-fit-sources-cancelled",token:bodyTransfer.token},event.origin);
    bodyFitTransfer=null;return;
  }
  if(materialsTarget && event.origin===materialsOrigin && event.source===materialsTarget && m?.token===materialsToken &&
    ["ftx-materials-photo-cancelled","ftx-materials-photo-received"].includes(m.type)) {
    if(workbenchTransfer?.target===materialsTarget) workbenchTransfer=null;
    materialsTarget=null;materialsToken=null;window.opener=null;controls();
    status(m.type==="ftx-materials-photo-cancelled" ?
      "Material Workbench cancelled this return. Reopen the photo tool there or download the current records." :
      stripReturn ? "Distances received. Review and fill the matching row in the strip recorder." :
      "Photo records received by Material Workbench. Review them there and confirm the same wearer.");return;
  }
  const transfer=workbenchTransfer,origin=new URL(import.meta.url).origin;
  if(!transfer || event.origin!==origin || event.source!==transfer.target ||
    m?.type!=="ftx-photo-records-ready" || m.token!==transfer.token) return;
  transfer.target.postMessage(transfer.records ? {type:"ftx-photo-records",token:transfer.token,records:transfer.records} :
    {type:"ftx-photo-records-cancelled",token:transfer.token},origin);
  workbenchTransfer=null;
});
window.addEventListener("pagehide",()=>{
  if(materialsTarget) {
    materialsTarget.postMessage({type:"ftx-photo-records-cancelled",token:materialsToken},materialsOrigin);
    materialsTarget=null;materialsToken=null;window.opener=null;
  }
  clearBodyCapture(true); bodyPreparedSource=null; withdrawBodyTargets(); withdrawBodyPoints(); withdrawBodyStarts(); withdrawBodyFit(); withdrawTriangulation(); withdrawSection(true); withdrawCamera(); withdraw(true);
});
controls();
const photoQuery=new URL((window?.location || globalThis.location)?.href || "https://local.invalid/").searchParams;
const sampleVisit=[...photoQuery.keys()].every(key=>key.startsWith("utm_") || ["gclid","fbclid","sample"].includes(key));
if (sampleVisit && (!photoQuery.has("sample") || photoQuery.get("sample")==="sleeve") && !window.opener && !$("photo").files.length) void openSleeveSample();
