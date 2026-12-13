// Explicit user-selected evidence, bounded before transfer. Request identities and worker epochs
// prevent stale successes after input changes, failures, cancellation or replacement.
const $ = (id) => document.getElementById(id);
const sourceControls = [...document.querySelectorAll("#source input, #source select")];
const editControls = [...document.querySelectorAll("#edits textarea")];
let worker, epoch = 0, request = 0, pending = null;
let ready = false, busy = false, hasSheet = false;
let sheetSource = null, traceOptions = null, restoredEdits = null, draftLoading = false;
// A painted mask supplies the outlines. Equal pixel dimensions do not identify the sheet or crop.
let maskCrop = null;
let reviewPattern = null, workbenchTransfer = null;
const query = new URL((window?.location || globalThis.location)?.href || "https://local.invalid/").searchParams;
let useExhibitSheet = !query.has("blank") && query.get("sample") !== "blank" && ![...query.keys()].some(key => /(?:Import|Return)$/.test(key));
let runExhibitOnReady = useExhibitSheet;
let applyExhibitEdits = useExhibitSheet;
$("exhibitSource").hidden = !useExhibitSheet;
$("traceReferencePdf").hidden = !useExhibitSheet;
const urls = [], draftUrls = [], editFields = ["names", "targets", "labels"];
const editText = id => restoredEdits?.[id]?.displayed === $(id).value ? restoredEdits[id].text : $(id).value;

function controls() {
  for (const element of [...sourceControls, ...editControls]) element.disabled = busy;
  $("trace").disabled = busy || !ready || (!$("image").files.length && !useExhibitSheet);
  $("apply").disabled = busy || !ready || !hasSheet;
  $("cancel").disabled = !busy;
  $("saveDraft").disabled = busy || !hasSheet || !sheetSource?.source_sha256;
  $("draftFile").disabled = !hasSheet || !sheetSource?.source_sha256 || (busy && !draftLoading);
  $("openPattern").disabled = busy || !reviewPattern;
  $("openMaterials").disabled = busy || reviewPattern?.scale_status !== "FITTED";
}

function clearDraft() {
  $("draftDownloads").replaceChildren();
  for(const url of draftUrls.splice(0)) URL.revokeObjectURL(url);
}
function clearResults() {
  $("traceReading").hidden = true; $("traceJump").href = "#source"; $("traceJump").textContent = "Open the sheet ↓";
  reviewPattern = null; $("openPattern").disabled = $("openMaterials").disabled = true;
  if(workbenchTransfer) workbenchTransfer.pattern = null;
  clearDraft();
  $("results").hidden = true;
  $("files").replaceChildren();
  $("pictures").replaceChildren();
  $("pieces").replaceChildren();
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
}

function error(message) {
  clearResults();
  $("error").textContent = message;
  $("error").hidden = false;
  $("status").textContent = "No current review was published.";
  busy = false;
  draftLoading = false;
  pending = null;
  controls();
}

function startWorker() {
  if (worker) worker.terminate();
  const generation = ++epoch;
  hasSheet = ready = busy = false;
  sheetSource = traceOptions = restoredEdits = null; draftLoading = false;
  pending = null;
  clearResults();
  $("error").hidden = true;
  $("status").textContent = "Loading local tracing engine…";
  controls();
  try {
    worker = new Worker(new URL("./trace-worker.js", import.meta.url), { type: "module" });
  } catch (e) {
    error(`Could not start the tracing worker: ${e.message || e}`);
    return;
  }
  worker.onmessage = ({ data: msg }) => {
    if (generation !== epoch) return;
    if (msg.type === "loadError") {
      ready = hasSheet = false;
      error(`Could not load web/pkg: ${msg.message}. Rebuild the browser bundle and reload.`);
      return;
    }
    if (msg.type === "ready") {
      ready = true;
      $("status").textContent = useExhibitSheet ? "Ready to trace the studio sample." : "Ready. Choose a PNG, JPEG or WebP and trace it.";
      controls();
      if (runExhibitOnReady) {
        runExhibitOnReady = false;
        $("trace").click();
      }
      return;
    }
    if (msg.request !== pending) return;
    if (msg.type === "error") { error(msg.message); return; }
    if (msg.type === "result") {
      busy = false;
      pending = null;
      if(!hasSheet) sheetSource = { source_sha256: msg.report.source_sha256, ...(msg.report.mask_sha256 ? { mask_sha256: msg.report.mask_sha256 } : {}), options: traceOptions };
      hasSheet = true;
      if (applyExhibitEdits) {
        // The studio sample's unedited trace is replaced at once by its edited review. Showing it would only
        // start image loads that apply's clearResults() revokes mid-flight (ERR_FILE_NOT_FOUND on every load).
        applyExhibitEdits = false;
        $("names").value = JSON.stringify({ pieces: {
          p1: { id: "back", name: "Back" }, p2: { id: "front", name: "Right front" }, p3: { id: "sleeve", name: "Sleeve" }
        } }, null, 2);
        $("targets").value = JSON.stringify([{ reference: "back/e2", target_mm: 180 }], null, 2);
        controls();
        $("apply").click();
        return;
      }
      show(msg);
      controls();
    }
  };
  worker.onerror = (event) => {
    if (generation !== epoch) return;
    ready = hasSheet = false;
    error(`Tracing engine failed to load or run: ${event.message || "unknown error"}. Rebuild web/pkg and reload this page.`);
  };
}

function begin() {
  draftLoading = false;
  clearResults();
  $("error").hidden = true;
  busy = true;
  pending = ++request;
  $("status").textContent = "Computing locally… Cancel discards this worker and its current sheet.";
  controls();
  return pending;
}

function cropCoordinates() {
  const text = $("crop").value.trim();
  return text ? text.split(",").map(s => s.trim() ? Number(s) : Number.NaN) : null;
}

function imageOptions() {
  const numberText = (id, label) => {
    // A partially typed number such as "-" has the same value as an empty optional input.
    if ($(id).validity?.badInput) throw new Error(`${label} must be a number.`);
    return $(id).value.trim();
  };
  const crop = cropCoordinates();
  const stroke = numberText("stroke", "Stroke width");
  const area = numberText("area", "Area fraction");
  const polarity = $("invert").value;
  const options = {
    channel: $("channel").value,
    threshold: $("threshold").value,
    invert: polarity === "auto" ? null : polarity === "yes",
    dashes: $("dashes").checked,
    min_area_frac: area ? Number(area) : Number.NaN,
  };
  if (crop) {
    if (crop.length !== 4 || crop.some(n => !Number.isSafeInteger(n) || n < 0)) {
      throw new Error("Crop must be four nonnegative integers: x,y,width,height.");
    }
    options.crop = crop;
  }
  if (stroke) {
    options.stroke = Number(stroke);
    if (!Number.isFinite(options.stroke)) throw new Error("Stroke width must be finite.");
  }
  if (!Number.isFinite(options.min_area_frac)) throw new Error("Area fraction must be finite.");
  // `ftx trace`'s other flags; an empty box keeps the default and the engine refuses what the flag refuses.
  const integers = (text, n, what) => {
    const parts = text.split(",").map((s) => s.trim());
    if (parts.length !== n || parts.some((s) => !s || !Number.isSafeInteger(Number(s)) || Number(s) < 0)) {
      throw new Error(`${what} must be ${n} nonnegative integers separated by commas.`);
    }
    return parts.map(Number);
  };
  const erase = $("erase").value.trim();
  if (erase) options.erase = erase.split(";").map((s) => s.trim()).filter(Boolean).map((r) => integers(r, 4, "Each erase rectangle"));
  // An edited mask replaces the image-to-mask step, whose settings the engine then refuses.
  const masked = $("mask").files.length > 0;
  if (masked) { delete options.channel; delete options.threshold; delete options.invert; }
  const bg = $("bg").value.trim();
  if (bg && !masked) options.bg_rgb = integers(bg, 3, "Background");
  for (const [id, key, label] of [...(masked ? [] : [["close", "close_px", "Close gaps"]]), ["open", "open_px", "Remove specks"],
    ["cornerDeg", "corner_deg", "Sharp corner"], ["softDeg", "soft_deg", "Rounded corner"],
    ["simplify", "simplify_frac", "Straight-run tolerance"], ["smooth", "smooth_px", "Outline smoothing"]]) {
    const raw = numberText(id, label);
    if (!raw) continue;
    const n = Number(raw);
    if (!Number.isFinite(n)) throw new Error(`${label} must be a number.`);
    options[key] = n;
  }
  return options;
}

$("trace").onclick = async () => {
  const id = begin(), generation = epoch;
  hasSheet = false;
  sheetSource = restoredEdits = null;
  $("names").value = "{}"; $("targets").value = "[]"; $("labels").value = "[]";
  try {
    const settings = imageOptions();
    const options = JSON.stringify(settings);
    const maskFile = $("mask").files[0];
    if (maskFile) {
      if (maskFile.size > 16 * 1024 * 1024) throw new Error("Select an edited mask PNG no larger than 16 MiB.");
      const crop = settings.crop?.join(",") ?? "full";
      if (maskCrop !== null && maskCrop !== crop) {
        $("mask").value = "";
        maskCrop = null;
        throw new Error("The crop changed. The previous mask was cleared. Select a mask for this crop or trace again without one.");
      }
      maskCrop = crop;
    }
    let file = $("image").files[0];
    if (!file && useExhibitSheet) {
      const response = await fetch(new URL("./atelier-assets/trace-bolero.png", import.meta.url));
      if (!response.ok) throw Error("Could not load the bolero studio sample. Retry or select a local image.");
      file = await response.blob();
      if (generation !== epoch || pending !== id) return;
    }
    if (!file || file.size > 16 * 1024 * 1024) throw new Error("Select a PNG, JPEG or WebP no larger than 16 MiB.");
    traceOptions = options;
    const bytes = await file.arrayBuffer();
    const mask = maskFile ? await maskFile.arrayBuffer() : null;
    if (generation !== epoch || pending !== id) return;
    worker.postMessage({ type: "trace", request: id, bytes, mask, options }, mask ? [bytes, mask] : [bytes]);
  } catch (e) {
    if (generation === epoch && pending === id) error(String(e.message || e));
  }
};

$("apply").onclick = () => {
  const id = begin();
  const names = editText("names"), targets = editText("targets"), labels = editText("labels");
  if ([names, targets, labels].some((s) => new TextEncoder().encode(s).length > 256 * 1024)) {
    error("Each JSON input must be at most 256 KiB.");
    return;
  }
  worker.postMessage({ type: "review", request: id, names, targets, labels });
};

$("cancel").onclick = () => { applyExhibitEdits = false; startWorker(); };
$("loadTraceExample").onclick = () => {
  for (const control of sourceControls) {
    if (control instanceof HTMLSelectElement) control.selectedIndex = 0;
    else if (control.type === "checkbox") control.checked = control.defaultChecked;
    else control.value = control.defaultValue;
  }
  useExhibitSheet = runExhibitOnReady = applyExhibitEdits = true;
  maskCrop = null;
  $("exhibitSource").hidden = false;
  $("traceReferencePdf").hidden = false;
  startWorker();
};
// Pressing Trace keeps focus in the box being typed in. Its blur would fire `change` mid-press and withdraw the
// review, so the page collapsed under the pointer, the press ended off the button and the click was lost. The click
// reads the typed value itself (the box's change is then ignored, below).
$("trace").addEventListener("mousedown", (event) => event.preventDefault());
const sameTraceOptions = () => { try { return JSON.stringify(imageOptions()) === traceOptions; } catch { return false; } };
// Withdraw a review while typing, before a pending tab can request it. Keep the editor text until
// the change is committed, so undoing a partial input doesn't discard names or scale targets.
for (const input of sourceControls) {
  if (input.type !== "text" && input.type !== "number") continue;
  input.addEventListener("input", () => {
    if (busy) return;
    if (hasSheet && sameTraceOptions()) {
      if ($("apply").disabled) {
        controls();
        $("status").textContent = "Original settings restored. Apply edits to produce a new review.";
      }
      return;
    }
    runExhibitOnReady = applyExhibitEdits = false;
    if (!hasSheet) return;
    clearResults();
    $("apply").disabled = $("saveDraft").disabled = $("draftFile").disabled = true;
    $("status").textContent = "Tracing settings changed. Trace the sheet again.";
  });
}
for (const input of sourceControls) input.addEventListener("change", () => {
  // Source or trace-setting changes require a new trace, not an edit of the old sheet. A typed box reports its
  // change on blur. Starting a trace disables, and so blurs, the focused box while that trace reads its value; and
  // after a trace, settings equal to the shown sheet's change nothing. (Source controls are disabled while busy, so
  // the user cannot change them during a trace; a pending draft load still yields to an actual source-setting change.)
  if (input !== $("image") && input !== $("mask") && ((busy && !draftLoading) || (hasSheet && sameTraceOptions()))) return;
  runExhibitOnReady = applyExhibitEdits = false;
  const clearMask = input === $("image") && maskCrop !== null;
  if (input === $("image")) {
    if (clearMask) $("mask").value = "";
    useExhibitSheet = false;
    $("exhibitSource").hidden = true;
    $("traceReferencePdf").hidden = true;
  }
  if (input === $("mask") || input === $("image")) {
    // On a blank page a mask can be chosen before the first image.
    maskCrop = $("mask").files.length && (useExhibitSheet || $("image").files.length)
      ? cropCoordinates()?.join(",") ?? "full" : null;
  }
  $("names").value = "{}"; $("targets").value = "[]"; $("labels").value = "[]";
  // An idle, loaded worker is kept: its next trace frees and replaces the sheet, and Trace stays usable instead of
  // waiting for the engine to load again after every edited setting.
  if (!ready || busy) { startWorker(); return; }
  hasSheet = false;
  sheetSource = traceOptions = restoredEdits = null; draftLoading = false;
  pending = null;
  clearResults();
  $("error").hidden = true;
  $("status").textContent = clearMask
    ? "Ready. The previous mask was cleared. Select a matching mask if needed, then trace the new image."
    : "Ready. Trace the sheet with the current source and settings.";
  controls();
});
for (const id of editFields) $(id).addEventListener("input", () => {
  if(restoredEdits) delete restoredEdits[id];
  if(draftLoading) { pending = null; busy = draftLoading = false; controls(); }
  clearResults();
  $("status").textContent = "Edits have changed. Apply them to produce a new review.";
});

function checkDraftEdits(draft) {
  for(const id of editFields) if(typeof draft[id]!=="string" || new Blob([draft[id]]).size>256*1024) {
    throw Error("Each draft editor must be UTF-8 text of at most 256 KiB.");
  }
}
$("saveDraft").onclick = () => {
  if(busy || !hasSheet || !sheetSource?.source_sha256) return;
  clearDraft();
  try {
    const draft={schema:"ftx-trace-edits/1",...sheetSource,...Object.fromEntries(editFields.map(id=>[id,editText(id)]))};
    checkDraftEdits(draft);
    const text=JSON.stringify(draft,null,2);
    if(new Blob([text]).size>8*1024*1024) throw Error("Tracing draft exceeds 8 MiB.");
    const url=URL.createObjectURL(new Blob([text],{type:"application/json"})),a=document.createElement("a");
    draftUrls.push(url);a.href=url;a.download="trace-edits.json";a.textContent="trace-edits.json";$("draftDownloads").append(a);
    $("status").textContent="Edits draft ready to download; apply edits separately for a current review.";
  } catch(e) {error(String(e.message || e));}
};
$("draftFile").addEventListener("change",async()=>{
  const file=$("draftFile").files[0];
  if(!file || !hasSheet || !sheetSource?.source_sha256 || (busy && !draftLoading)) return;
  const id=begin(),generation=epoch;draftLoading=true;$("draftFile").value="";controls();
  try {
    if(file.size>8*1024*1024) throw Error("Tracing draft exceeds 8 MiB; no source was read.");
    const bytes=await file.arrayBuffer();
    if(generation!==epoch || pending!==id) return;
    const draft=JSON.parse(new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(bytes));
    if(!draft || draft.schema!=="ftx-trace-edits/1" || Object.keys(draft).length!==(sheetSource.mask_sha256 ? 7 : 6) ||
      draft.source_sha256!==sheetSource.source_sha256 || draft.mask_sha256!==sheetSource.mask_sha256 || draft.options!==sheetSource.options) {
      throw Error("Draft must match the original traced image, edited mask and tracing settings.");
    }
    checkDraftEdits(draft);restoredEdits={};
    for(const key of editFields) {$(key).value=draft[key];restoredEdits[key]={text:draft[key],displayed:$(key).value};}
    busy=draftLoading=false;pending=null;controls();
    $("status").textContent="Edits draft loaded. Apply edits and audit to produce a current review.";
  } catch(e) {
    if(generation!==epoch || pending!==id) return;
    error(String(e.message || e));$("status").textContent="Draft not loaded; current edits are unchanged.";
  }
});

function show({ report, files }) {
  $("summary").textContent = `Review only — scale: ${report.scale_status}; audit: ${report.audit.summary.ok ? "no errors" : "errors to resolve"}`;
  $("details").textContent = JSON.stringify(report, null, 2);
  $("limits").textContent = report.no_claim;
  $("scaleWarning").textContent = report.scale_fit?.warning || "";
  for (const piece of report.pieces) {
    const p = document.createElement("p");
    p.textContent = `${piece.id}: edges ${piece.edges.join(", ")}; corners ${piece.vertices.join(", ")}`;
    $("pieces").append(p);
  }
  const extraViews = document.createElement("details"), extraTitle = document.createElement("summary"), extraGrid = document.createElement("div");
  extraTitle.textContent = "Inspect the audit overlay and source crops";
  extraGrid.className = "wb-trace-crops"; extraViews.append(extraTitle, extraGrid);
  for (const { name, bytes } of files) {
    const png = name.endsWith(".png");
    const blob = new Blob([bytes], { type: png ? "image/png" : name.endsWith(".zip") ? "application/zip" : "application/json" });
    if(name === "pattern.json") reviewPattern = {pattern:blob,source_sha256:report.source_sha256,scale_status:report.scale_status};
    const url = URL.createObjectURL(blob);
    urls.push(url);
    const a = document.createElement("a");
    a.href = url; a.download = name.split("/").pop(); a.textContent = name;
    $("files").append(a);
    if (png && name !== "mask.png") {
      const figure = document.createElement("figure"), image = document.createElement("img"), caption = document.createElement("figcaption");
      const primary = name === "overlay.png";
      image.src = url; image.loading = primary ? "eager" : "lazy";
      caption.textContent = primary ? "Traced contours and edge identifiers" : name === "round0_audit.png" ? "Round-zero audit overlay" : "Source crop · " + name.split("/").pop().replace(/\.png$/, "");
      image.alt = caption.textContent;
      figure.append(image, caption); (primary ? $("pictures") : extraGrid).append(figure);
    }
  }
  if (extraGrid.childElementCount) $("pictures").append(extraViews);
  $("results").hidden = false;
  $("traceReading").textContent = `${report.pieces.length} pieces · ${report.scale_status.toLowerCase()} scale` +
    (report.scale_fit?.targets?.length ? ` · ${report.scale_fit.targets[0].fitted_mm.toFixed(1)} mm on ${report.scale_fit.targets[0].ref}` : "");
  $("traceReading").hidden = false; $("traceJump").href = "#results"; $("traceJump").textContent = "See the traced pieces ↓";
  $("status").textContent = "Review ready. Inspect the scale residuals and every audit finding.";
}

function openWorkbench(page) {
  if(busy || !reviewPattern) return;
  if(page==="materials.html" && reviewPattern.scale_status!=="FITTED") return;
  if(workbenchTransfer && !workbenchTransfer.target.closed) {
    $("status").textContent="A Workbench handoff is still opening. Finish or close that tab before opening another.";return;
  }
  const token=Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,"0")).join("");
  const url=new URL(page,import.meta.url);url.searchParams.set("traceImport",token);
  const target=window.open(url.href,"_blank");
  if(!target) {$("status").textContent="Workbench popup blocked. Download pattern.json and open it in the Workbench instead.";return;}
  workbenchTransfer={target,token,...reviewPattern};
  $("status").textContent=page==="materials.html" ?
    "Material Workbench opened. Review the traced pattern, assign materials and explicitly bind before running a consumer." :
    "Workbench opened. Choose measurement evidence and run its ordinary checks there.";
}
$("openPattern").onclick = () => openWorkbench("index.html");
$("openMaterials").onclick = () => openWorkbench("materials.html");
window.addEventListener("message",event=>{
  const transfer=workbenchTransfer,origin=new URL(import.meta.url).origin,m=event.data;
  if(!transfer || event.origin!==origin || event.source!==transfer.target ||
    m?.type!=="ftx-trace-pattern-ready" || m.token!==transfer.token) return;
  transfer.target.postMessage(transfer.pattern ? {type:"ftx-trace-pattern",token:transfer.token,
    pattern:transfer.pattern,source_sha256:transfer.source_sha256} :
    {type:"ftx-trace-pattern-cancelled",token:transfer.token},origin);
  workbenchTransfer=null;
});

window.addEventListener("beforeunload", () => { worker?.terminate(); for (const url of [...urls,...draftUrls]) URL.revokeObjectURL(url); });
startWorker();
