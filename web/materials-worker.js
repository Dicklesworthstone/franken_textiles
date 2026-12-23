// The only network request loads the local application bundle. User evidence is never uploaded.
// Every operation carries explicit inputs; no old pattern/drape survives a failed replacement.
import init, * as ftx from "./pkg/ftx_wasm.js?v=2026-12-08.1";
const EXPECTED_WASM_STAMP = "ftx-wasm-interface/2026-12-08.1";
let failure = null, active = null;
const ready = init({ module_or_path: new URL("./pkg/ftx_wasm_bg.wasm?v=2026-12-08.1", import.meta.url) }).then(() => {
  if ((typeof ftx.initSync === "function" || "wasm_interface_stamp" in ftx) &&
      (typeof ftx.wasm_interface_stamp !== "function" || ftx.wasm_interface_stamp() !== EXPECTED_WASM_STAMP)) {
    throw new Error("Stale web/pkg bundle: rebuild web/pkg via ./tools/build_web.sh");
  }
  postMessage({ type: "ready" });
}).catch(e => {
  failure = e; postMessage({ type: "loadError", message: String(e.message || e) });
});
self.ftxProgress = text => postMessage({ type: "progress", request: active, text });
const json = text => JSON.parse(text);
const MAX_NEDO_WEIGHTS_BYTES = 16 * 1024 * 1024;
function checkedNedoBytes(raw) {
  const bytes = raw instanceof Uint8Array
    ? raw
    : ArrayBuffer.isView(raw)
      ? new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength)
      : raw instanceof ArrayBuffer || Object.prototype.toString.call(raw) === "[object ArrayBuffer]"
        ? new Uint8Array(raw)
        : null;
  if (!bytes || bytes.byteLength === 0 || bytes.byteLength > MAX_NEDO_WEIGHTS_BYTES) {
    throw Error("Local NeDO weights file must be 1 byte to 16 MiB.");
  }
  return bytes;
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
function checkedArmPose(value) {
  const keys = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value) : null;
  if (!keys || keys.length !== 2 || !Object.hasOwn(value, "left_abduction_deg") || !Object.hasOwn(value, "right_abduction_deg") ||
      [value.left_abduction_deg, value.right_abduction_deg].some(angle => !Number.isFinite(angle) || angle < 0 || angle > 180)) {
    throw Error("Independent arm pose needs only finite left_abduction_deg and right_abduction_deg from 0 to 180 degrees.");
  }
  return { left_abduction_deg: value.left_abduction_deg, right_abduction_deg: value.right_abduction_deg };
}
function checkedThumbPose(value) {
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
const file = (name, value, mime = "application/json") => ({ name, text: typeof value === "string" ? value : JSON.stringify(value, null, 2), mime });
// Display only: never recalculate a price, rank an offer, or alter source-bearing JSON.
// The self-contained review has no scripts, external assets, source links or network requests.
function stockReview(plan) {
  const parts = [], encoder = new TextEncoder(); let bytes = 0;
  const escape = value => {
    const text = String(value ?? "Unknown");
    if (text.length > 32768) throw Error("A review field exceeds 32,768 characters; inspect the original JSON.");
    return text.replace(/[&<>"']/g, c => ({"&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;", "'":"&#39;"})[c]);
  };
  const add = html => {
    bytes += encoder.encode(html).byteLength;
    if (bytes > 4 * 1024 * 1024) throw Error("Stock review exceeds 4 MiB; original JSON products remain available.");
    parts.push(html);
  };
  const number = value => Number.isFinite(value) ? String(value) : "Unknown";
  const row = values => add(`<tr>${values.map(value => `<td>${escape(value)}</td>`).join("")}</tr>`);
  const table = (caption, headings) => {
    add(`<table><caption>${escape(caption)}</caption><thead><tr>${headings.map(h => `<th scope="col">${escape(h)}</th>`).join("")}</tr></thead><tbody>`);
  };
  const end = () => add("</tbody></table>");
  if (plan.schema !== "ftx-finite-stock-plan/1" || !Array.isArray(plan.markers)) throw Error("Stock review requires a complete native plan.");
  const optimization = plan.optimization, pricing = plan.purchasing, market = plan.request?.pricing?.market;
  const objective = optimization?.objective;
  const label = objective === "minimize_purchase_cost" ? "Lower quoted purchase cost" :
    objective === "minimize_stock_count" ? "Use fewer stock items" :
    objective === "minimize_gross_area" ? "Use less whole-stock area" : "First complete cutting layout";
  if (pricing && (!Array.isArray(pricing.stocks) || pricing.stocks.length !== plan.markers.length || market?.currency !== pricing.currency ||
    pricing.stocks.some((s, i) => s.identity?.stock_index !== i || s.identity.stock_id !== plan.markers[i].id ||
      s.identity.used !== Boolean(plan.markers[i].placements?.length)))) throw Error("Stock review lost inventory or currency correspondence.");
  const money = amount => {
    if (!Number.isFinite(amount) || !pricing) return "Not evaluated / unknown";
    const display = Number(amount.toPrecision(12));
    return `${display === amount ? "" : "≈"}${display} ${pricing.currency}`;
  };
  add(`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>Stock and purchasing review · FrankenTextiles</title><style>
body{font:16px/1.5 system-ui,sans-serif;color:#172c36;margin:2rem auto;padding:0 1rem;max-width:1100px}h1{line-height:1.2}
table{border-collapse:collapse;width:100%;margin:1.5rem 0;font-size:.9rem}caption{text-align:left;font-weight:700;margin:.5rem 0}th,td{padding:.5rem;text-align:left;border:1px solid #cbd9dc;vertical-align:top;overflow-wrap:anywhere}
th{background:#f3f6f5}code{overflow-wrap:anywhere}details{margin:1rem 0}.notice{padding:1rem;border-left:4px solid #145b68;background:#f3f6f5}
@media print{body{max-width:none;margin:0}thead{display:table-header-group}tr{break-inside:avoid}}</style></head><body>
<h1>${escape(label)}</h1><p class="notice">Complete cutting layout. This review displays the native result; it does not recalculate costs or certify physical cutting.</p>`);
  if (optimization) {
    const status = optimization.budget_exhausted ? "Search budget reached. The best complete layout found is retained; a cheaper or smaller layout may remain." :
      optimization.lattice_optimal && optimization.termination === "lattice_exhausted" ?
        "No better layout remains on the declared placement grid and allowed orientations. This is not a continuous-space global optimum." :
        "Search completion is not established. Inspect the original optimization record.";
    add(`<p>${escape(status)}</p>`);
    table("First complete layout versus selected layout", ["Result", "Stock items", "Whole-stock area (m²)", "Quoted item total"]);
    for (const [name, use] of [["First complete", optimization.baseline], ["Selected", optimization.selected]]) {
      row([name, number(use?.stock_count), number(use?.gross_area_m2), money(use?.purchase_cost)]);
    }
    end();
    const stop = optimization.termination === "lattice_exhausted" ? "Grid search completed" :
      optimization.termination === "work_limit" ? "Geometry work limit reached" :
      optimization.termination === "backtrack_limit" ? "Placement reconsideration limit reached" : "Unknown; inspect the original report";
    add(`<p>${escape(stop)}. Candidate checks: ${escape(number(plan.candidates))}. Geometry work units: ${escape(number(plan.work_used))}.</p>`);
  } else add("<p>This is a feasible first-complete result, not a minimum-cost or minimum-waste claim.</p>");
  if (pricing) {
    add(`<h2>Purchasing basis</h2><p>Selected whole-item total: <strong>${escape(money(pricing.least_observed_independent_order_total))}</strong>.
Comparison covers admitted whole-item offers only. Unknown or excluded offers are not proved more expensive.</p>`);
    table("Declared market — not a live availability check", ["As of", "Region", "Quality / condition", "Cost terms", "Maximum observation age (days)"]);
    row([market.as_of_at ?? market.as_of, market.region, market.quality, market.terms, number(market.max_age_days)]); end();
    add(`<p>${pricing.complete_observed_quantity_coverage === true ? "Every selected offer has sufficient observed quantity." :
      "At least one selected offer lacks confirmed quantity coverage; availability is not established."} Stock is not reserved and no purchase is executed.</p>`);
  } else add("<p>Purchase costs were not evaluated. Unknown prices must not be interpreted as free stock.</p>");
  table("Physical stock — each selected item is charged once", ["Stock item", "Allocation", "Cut pieces", "Whole area (m²)", "Eligible whole-item cost", "Chosen offer", "Observed", "Quantity evidence"]);
  for (const [i, marker] of plan.markers.entries()) {
    const price = pricing?.stocks[i], selected = Boolean(marker.placements?.length);
    const offer = price?.offers?.find(o => o.quote?.offer_id === price.least_observed_offer_id);
    row([marker.id, selected ? "Selected" : pricing && !offer ? "Excluded from priced search" : "Not selected",
      number(marker.placements?.length), number(marker.gross_area_m2), money(price?.least_observed_order_cost),
      price?.least_observed_offer_id ?? "None", offer?.quote?.observed_at ?? offer?.quote?.observed_on ?? "Unknown",
      offer ? offer.quantity_sufficiency_observed === true ? "Observed sufficient" : "Unknown" : "Not evaluated"]);
  }
  end();
  if (pricing) {
    for (const stock of pricing.stocks) {
      add(`<h2>${escape(stock.identity.stock_id)} — offer evidence</h2>`);
      if (stock.binding_refusal) add(`<p>${escape(stock.binding_refusal.message)}</p>`);
      table("Admitted offers and exclusions retained by the native evaluator", ["Offer", "Result", "Whole-order cost", "Observed", "Source / diagnostic"]);
      const observation = q => q?.observed_at ?? q?.observed_on ?? "Unknown";
      for (const offer of stock.offers ?? []) row([offer.quote?.offer_id,
        offer.quote?.offer_id === stock.least_observed_offer_id ? "Lowest admitted offer for this item" : "Admitted alternative",
        money(offer.order_cost), observation(offer.quote), offer.quote?.source]);
      for (const excluded of stock.source_exclusions ?? []) row([excluded.quote?.offer_id,
        `Excluded: ${String(excluded.reason ?? "unknown reason").replaceAll("_", " ")}`, "Not admitted", observation(excluded.quote), excluded.quote?.source]);
      for (const excluded of stock.stock_exclusions ?? []) row([excluded.quote?.offer_id,
        "Exact-item qualification failed", "Not admitted", observation(excluded.quote), excluded.reason]);
      for (const failed of stock.source_refusals ?? []) row([failed.offer_id, "Source evaluation refused", "Not admitted", "Unknown", failed.refusal?.message]);
      end();
    }
    add("<p>Consumed regions change a stock item's identity. Requalify its remaining-item price before reusing a residual request; the original whole-hide price is not transferred automatically.</p>");
  }
  add(`<h2>Replay and limits</h2><p>Keep the original plan, residual request and purchasing JSON downloads. This HTML is a display, not an input or accounting settlement record. A cost prefixed with ≈ is rounded for display to 12 significant digits; original JSON retains full precision. No taxes, shipping, discounts, exchange rates or offcut values are inferred.</p>
<p>Pattern identity: <code>${escape(plan.pattern_sha256)}</code><br>Stock request identity: <code>${escape(plan.request_sha256)}</code></p>
<p>Source-qualified geometry and offer eligibility are not measured garment fit, machine qualification or hardware authorization.</p></body></html>`);
  return parts.join("");
}
function budget(msg) {
  let bytes = 0;
  for (const value of [...Object.values(msg), ...Object.values(msg.outfit || {}),
    ...Object.values(msg.benchInputs || {}), ...Object.values(msg.benchPieces || {})]) {
    if (typeof value === "string") bytes += new TextEncoder().encode(value).byteLength;
  }
  if (bytes > 64 * 1024 * 1024) throw Error("Combined JSON inputs exceed 64 MiB.");
  if (msg.bytes?.byteLength > 256 * 1024 * 1024) throw Error("Body model exceeds 256 MiB.");
}

// Labels follow the local long axis even on the two diagonals. Apply the
// planner's transform before flipping the roll's y coordinate for the page.
function benchMap(placements, pieces, w, h, finite, worksheet) {
  const em = w/42;
  const byId = new Map(pieces.map(p => [p.id,p]));
  const parts = [`<svg xmlns="http://www.w3.org/2000/svg" viewBox="${-em} ${-4.5*em} ${w+2*em} ${h+10*em}"
    font-family="sans-serif" font-size="${em}" fill="#173f3d">
    <title>Swatch map with sample IDs and grip lines</title>
    <rect x="-100%" y="-100%" width="300%" height="300%" fill="#faf7ef"/>
    <text y="${-2.4*em}" font-size="${1.7*em}" font-weight="bold">Swatch map</text>
    <text x="${w/2}" y="${-2.4*em}" text-anchor="middle">Kit ${worksheet.slice(0,12)}</text>
    <text x="${w}" y="${-2.4*em}" text-anchor="end" font-weight="bold">0° AXIS ↑</text>
    <text y="${-0.8*em}">${pieces.length} cuts · ${w} mm wide · ${finite ? h+" mm remnant" : "allow "+Math.ceil(h)+" mm along the roll"}</text>
    <rect width="${w}" height="${h}" fill="#fff" stroke="#80796c" stroke-width="0.6"/>
    <text y="${h+1.55*em}">M mass · T thickness · F friction · U unlike surface</text>
    <text y="${h+2.95*em}">B bending · S weighted strip · dashed lines mark grips</text>
    <text y="${h+4.35*em}" font-weight="bold">Reserve CHECK samples · Diagram only</text>
    <g transform="translate(0 ${h}) scale(1 -1)" text-anchor="middle" font-weight="bold">`];
  for (const {piece, transform:[u,v]} of placements) {
    // All printed IDs are local codes. Specimen and supplier strings stay in the worksheet.
    const {id,vertices:{c:[width,len]}} = byId.get(piece);
    const strip = id.startsWith("S");
    const [fill,ink] = id.endsWith("_CHECK") ? ["#f4c095","#692f19"] :
      id.endsWith("_FIT") ? ["#9fd2bd","#103f36"] : ["#e0e8e7","#254750"];
    const size = Math.min(15,width*.58,(len-(strip?50:0))/(id.length*.78));
    parts.push(`<g transform="matrix(${u[0]} ${v[0]} ${u[1]} ${v[1]} ${u[2]} ${v[2]})" fill="${ink}">
      <rect width="${width}" height="${len}" fill="${fill}" stroke="${ink}" stroke-width=".85"/>`);
    if (strip) parts.push(`<path d="M0 25H${width}M0 ${len-25}H${width}" stroke="${ink}" stroke-dasharray="4 2"/>`);
    parts.push(`<text font-size="${size}" dy=".35em"
      transform="translate(${width/2} ${len/2}) rotate(${u[1] < -.5 ? -90 : 90}) scale(1 -1)">${id}</text></g>`);
  }
  return parts.join("") + "</g></svg>";
}

// A swatch is a separate cut, even when its dimensions match a held-out partner.
// Keep the long dimension in local +y. The native planner turns the grain to +y
// on the roll, so a 45° strip needs a diagonal *grain*, not a rotated cut box.
function benchLayout(kit, {width, gap, margin, today, stock}, files) {
  if (![width, gap, margin].every(Number.isFinite) || width <= 0 || gap < 0 || margin < 0) {
    throw Error("Enter a positive width and nonnegative gap and margin in mm.");
  }
  if (stock && (!stock.id || stock.id.length > 80 || ![stock.length,stock.step].every(n => Number.isFinite(n) && n > 0))) {
    throw Error("Supply a unique stock ID, positive length and positive placement grid in mm.");
  }
  const pieces = [], samples = [];
  for (const item of kit.swatches) {
    const [w,h] = item.dimensions_mm;
    const bend = item.id === "peirce_cantilever_strips";
    const strip = item.id.startsWith("weighted_strip_");
    const square = item.id === "mass_squares";
    const code = bend ? "B" : strip ? "S" : square ? "M" :
      item.id === "thickness_unloaded_stack" ? "T" : item.id === "inclined_plane_skin_and_self" ? "F" :
      item.id.startsWith("inclined_plane_unlike_") ? "U" : null;
    if (!code || (bend && item.quantity !== 6) || (strip && item.quantity !== 2) ||
        (square && item.quantity !== kit.min_repeats + 2) ||
        ![0,45,90].includes(item.orientation_deg ?? 0)) {
      throw Error("Review the new swatch protocol before laying it out.");
    }
    for (let i=0; i<item.quantity; i++) {
      // The Peirce procedure names three directions in a single worksheet
      // row. Assign one FIT coupon and one CHECK coupon per direction.
      const angle = bend ? [0,90,45][Math.floor(i/2)] : item.orientation_deg ?? 0;
      const heldOut = square ? i >= kit.min_repeats : i % 2 === 1;
      const part = heldOut ? "CHECK" : "FIT";
      const label = bend || strip ? code + angle : code + String(i+1).padStart(2,"0");
      const id = bend || strip || square ? label + "_" + part : label;
      if (bend || strip || square) samples.push({id, angle, part, strip, square});
      const span = Math.min(w,h)*.7;
      const dx = angle === 0 ? 0 : span, dy = angle === 90 ? 0 : span;
      pieces.push({id, name:id, swatch:item.id, sim:false, cut:{qty:1}, sa:0,
        vertices:{a:[0,0],b:[w,0],c:[w,h],d:[0,h]},
        edges:["a","b","c","d"].map((from,j,r) => ({id:"e"+j, from, to:r[(j+1)%4]})),
        grain:[[(w-dx)/2,(h-dy)/2],[(w+dx)/2,(h+dy)/2]]});
    }
  }
  const pattern = {schema:"fabric-pattern/1", units:"mm", style:"BENCH", fabric:{}, pieces, seams:[],
    meta:{sa_mm:0, bench_worksheet_sha256:kit.worksheet_sha256, lot_id:kit.lot_id, material_id:kit.material_id}};
  // A hide has a measured boundary, never a roll width. Keep unrelated kits
  // distinct even when the entered stock dimensions coincide.
  const record = {id:"bench-"+kit.worksheet_sha256, name:"Swatch layout", form:kit.form,
    properties:stock ? {} : {width:{value:width/1000, unit:"m", evidence:"estimate", source:"entry", method:"Entered roll width"}},
    sources:{entry:{reference:"local:bench-layout", accessed_on:today, note:"Single-ply layout only"}}};
  const material = {id:record.id, record, allow_estimates:true};
  const bound = json(ftx.material_bind(JSON.stringify(pattern), JSON.stringify({
    schema:"ftx-material-bindings/1", default:material
  })));
  const common = {copies:1, gap_mm:gap, seam_allowance_mm:0};
  const options = JSON.stringify(stock ? {
    schema:"ftx-finite-stock-request/1",
    stocks:[{id:stock.id, material, outline_mm:[[0,0],[width,0],[width,stock.length],[0,stock.length]],
      grain_mm:[[0,0],[0,stock.length]], geometry_source:{reference:"local:bench-stock", accessed_on:today,
        note:"User-declared clean rectangle in mm, length along the selected 0 degree axis."}}],
    options:{...common, boundary_margin_mm:margin, step_mm:stock.step, work_limit:20000000}
  } : {...common, edge_margin_mm:margin, end_margin_mm:margin, nesting:{}});
  const job = json(stock ? ftx.stock_job(bound.pattern_json,options) : ftx.roll_job(bound.pattern_json,options,0));
  const plan = json(job.plan_json), markers = stock ? plan.markers : plan.rolls, marker = markers[0];
  if (bound.geometry_changed !== false || plan.pattern_sha256 !== bound.pattern_sha256 ||
      markers.length !== 1 || marker.placements.length !== pieces.length ||
      (stock && (stock.id !== marker.id || typeof job.residual_json !== "string"))) {
    throw Error("The marker does not match this kit and stock.");
  }
  const length = stock ? stock.length : marker.length_m*1000;
  if (job.preview_svg) files.push(file("bench-map.svg",benchMap(marker.placements,pieces,width,length,!!stock,kit.worksheet_sha256),"image/svg+xml"),
    file(stock ? "bench-stock.svg" : "bench-roll.svg",job.preview_svg,"image/svg+xml"));
  if (stock) files.push(file("bench-remaining.json",job.residual_json));
  files.push(file("bench-pattern.json",bound.pattern_json), file(stock ? "bench-stock.json" : "bench-options.json",options),
    file("bench-plan.json",job.plan_json));
  return {width, length, count:pieces.length, utilization:marker.utilization, samples,
    stock:stock?.id, nesting:marker.nesting, previewRefusal:job.preview_refusal?.message};
}

// The native bench reducer owns tan(theta), uncertainty and held-out checks.
// Unlike a sliding-force calibration, this estimate describes one inclined sled.
function benchContact(msg, report) {
  const input = json(msg.benchRequest), other = json(ftx.material_inspect(msg.benchPartner));
  const partner = other.selection, hash = other.snapshot.sha256, cond = input.conditioning;
  const test = input.unlike_friction?.[0], channel = report.diagnostics.unlike_friction[0];
  if (typeof msg.benchAdmitPair !== "boolean" || !/^[0-9a-f]{64}$/.test(hash) ||
      json(msg.benchPartner).expected_sha256 !== hash || cond.notes?.bench_partner_sha256 !== hash ||
      partner.expected_sha256 !== hash || partner.id !== test?.partner_material_id ||
      partner.id === report.material.id || hash === report.material_sha256 ||
      !["woven","knit","sheet","hide","nonwoven","laminate"].includes(partner.record?.form) ||
      (partner.record.structure?.specimen_origin === "synthetic_lab_test_only" && !report.synthetic_lab_only) ||
      input.unlike_friction.length !== 1 || report.diagnostics.unlike_friction.length !== 1 ||
      channel.property !== "friction_unlike:" + partner.id || channel.counterface !== test.series.counterface ||
      test.series.angle_unit !== "deg" || channel.evidence !== "measured" || !Number.isFinite(channel.mu_mean)) {
    throw Error("Use the exact sheet revision and single steady-slip series recorded for this partner.");
  }
  const source = report.material.sources.bench_kit_acquisition;
  return JSON.stringify({
    materials:[report.material_sha256,hash].sort(), allow_estimates:msg.benchAdmitPair,
    friction:{value:channel.mu_mean, unit:"1", evidence:"estimate", source:"bench", bounds:null,
      method:"Inclined-plane sled. Mean tan(steady slip angle) over FIT trials. Independent CHECK in coefficient units.",
      conditions:{specimen:report.material.id, partner:partner.id, counterface:channel.counterface,
        lot_id:cond.lot_id, temperature_c:String(cond.temperature_c), relative_humidity_pct:String(cond.relative_humidity_pct),
        conditioning_hours:String(cond.conditioning_hours), angle_sigma_deg:String(test.series.instrument_sigma),
        fit_count:String(channel.fit_count), check_count:String(channel.check_count), combined_sigma:String(channel.combined_sigma),
        check_peak_abs_mu:String(channel.check_peak_abs_mu), max_check_abs_mu:String(test.series.max_check_abs_mu),
        synthetic_lab_only:String(report.synthetic_lab_only)}},
    sources:{bench:{...source, reference:"local:ftx-bench-observations/1:sha256=" + report.input_sha256}}
  });
}

// Keep Rust's frozen JSON verbatim. Re-encoding selection numbers in JS can invalidate
// a material digest. Every variant starts from the original pattern, including its lining.
function benchTrio({ pattern, benchInputs, benchPieces = [], benchInterfacePool }) {
  const replacePairs = benchInterfacePool !== undefined;
  if (typeof ftx.material_bench_ingest !== "function" || (!replacePairs && typeof ftx.material_bind !== "function")) {
    throw Error("Rebuild web/pkg: bench ingestion and material binding are required.");
  }
  if (replacePairs) {
    if (typeof benchInterfacePool !== "string" || !Array.isArray(json(benchInterfacePool))) {
      throw Error("Bench friction observations must be a JSON array.");
    }
    if (typeof ftx.material_bind_with_interface_pool !== "function") {
      throw Error("Rebuild web/pkg: the selected friction observations require material_bind_with_interface_pool.");
    }
  }
  const forms = { woven_linen: "woven", bovine_leather: "hide", performance_knit: "knit" };
  const size = text => new TextEncoder().encode(text).byteLength;
  if (!benchInputs || Object.keys(benchInputs).length !== 3 || Object.keys(forms).some(key =>
      typeof benchInputs[key] !== "string" || size(benchInputs[key]) > 4 * 1024 * 1024)) {
    throw Error("Provide three bench observation files, each up to 4 MiB.");
  }
  const pieces = typeof pattern === "string" && json(pattern)?.pieces;
  if (!Array.isArray(pieces) || !pieces.length || pieces.length > 4096 ||
      !Array.isArray(benchPieces) || benchPieces.length > pieces.length ||
      benchPieces.some(id => typeof id !== "string" || !id.trim()) ||
      new Set(benchPieces).size !== benchPieces.length) {
    throw Error("Choose unique source piece IDs on a pattern with 1–4096 pieces.");
  }
  const selected = new Set(benchPieces);
  const targets = pieces.filter(p => selected.size ? selected.has(p.id) : !Object.hasOwn(p, "fabric"));
  if (selected.size && targets.length !== selected.size) throw Error("Unknown source piece in the bench selection.");
  const simulated = targets.filter(p => p.sim !== false);
  if (!simulated.length) throw Error("The bench substitution must reach a simulated source piece. Select the shell pieces explicitly.");

  const schema = '"schema":"ftx-material-bindings/1"';
  const variants = [`{"key":"baseline","changes":{${schema}}}`];
  const files = [file("original-pattern.json", pattern)], archetypes = [];
  if (replacePairs) files.push(file("bench-interface-pool.json", benchInterfacePool));
  const limit = 16 * 1024 * 1024;
  let bytes = 0;
  for (const [archetype, form] of Object.entries(forms)) {
    const input = benchInputs[archetype];
    try {
      const obs = json(input);
      if (obs?.form !== form || (obs.structure && Object.hasOwn(obs.structure, "archetype") &&
          obs.structure.archetype !== archetype)) throw Error(`Expected ${form} observations with a matching archetype.`);
      const raw = ftx.material_bench_ingest(input);
      const { report, material, selection_json: selection } = json(raw);
      const mechanics = material?.capabilities?.mechanical_coefficients;
      if (report?.schema !== "ftx-bench-ingest-report/1" || typeof selection !== "string" ||
          !report.material_sha256 || json(selection).expected_sha256 !== report.material_sha256 ||
          typeof mechanics?.ready !== "boolean") throw Error("Rebuild web/pkg: incomplete frozen bench selection.");

      // Check multiplication before repeating an embedded selection over many panels.
      if (bytes + size(selection) * (selected.size || 1) > limit) throw Error("Bench study request exceeds 16 MiB.");
      const edit = selected.size
        ? `"pieces":{${targets.map(p => JSON.stringify(p.id) + ":" + selection).join(",")}}`
        : `"default":${selection}`;
      const proposed = `{${schema},${edit}}`;
      if (bytes + size(proposed) > limit) throw Error("Bench study request exceeds 16 MiB.");
      const binding = replacePairs
        ? ftx.material_bind_with_interface_pool(pattern, proposed, benchInterfacePool)
        : ftx.material_bind(pattern, proposed);
      const bound = json(binding);
      // Only Rust matches observations to the final sheet hashes. Replay its complete
      // table, including an explicit empty replacement, without rewriting any numbers.
      const changes = replacePairs ? bound.changes_json : proposed;
      if (typeof changes !== "string") throw Error("Missing frozen bench changes for the supplied friction observations.");
      bytes += size(changes);
      if (bytes > limit) throw Error("Bench study request exceeds 16 MiB.");
      const pairs = replacePairs ? json(changes)?.interfaces : null;
      if (replacePairs && (!Array.isArray(pairs) || !Array.isArray(bound.pattern?.fabric?.interfaces) ||
          pairs.length !== bound.pattern.fabric.interfaces.length)) {
        throw Error("Missing or inconsistent friction table in the bench binding.");
      }
      const assignments = new Map(bound.pieces.map(p => [p.piece_id, p]));
      if (bound.geometry_changed !== false || targets.some(p =>
          assignments.get(p.id)?.material_sha256 !== report.material_sha256 ||
          assignments.get(p.id).inherited_default !== !selected.size)) {
        throw Error("Material binding did not apply the frozen selection to every requested piece.");
      }
      const status = ({ ready, refusal }) => ({ ready, refusal });
      archetypes.push({ archetype, changes_json: changes, material_id: report.material.id,
        ...(replacePairs ? { matched_interface_count: pairs.length } : {}),
        material_sha256: report.material_sha256, synthetic_lab_only: report.synthetic_lab_only,
        real_specimen_qualified: report.real_specimen_qualified,
        simulation_ready: mechanics.ready, mechanics_refusal: mechanics.refusal ?? null,
        drape_materials_without_self_contact: status(bound.drape_materials_without_self_contact),
        drape_materials_with_self_contact: status(bound.drape_materials_with_self_contact) });
      variants.push(`{"key":"${archetype}","changes":${changes}}`);
      files.push(file(`${archetype}/observations.json`, input), file(`${archetype}/ingest_report.json`, raw),
        file(`${archetype}/binding_report.json`, binding));
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) throw e;
      throw Error(`${archetype}: ${e.message || e}`);
    }
  }
  const study = `{"schema":"ftx-material-study/1","variants":[${variants.join(",")}]}`;
  if (size(study) > limit) throw Error("Bench study request exceeds 16 MiB.");
  files.unshift(file("study-request.json", study));
  return { files, result: { schema: "ftx-bench-trio-study/1", study_request_json: study,
    target_piece_ids: targets.map(p => p.id), simulated_target_piece_ids: simulated.map(p => p.id),
    archetypes, fit_claim: false, empirical_validation_claim: false, hardware_execution_authorized: false } };
}

// The input has already passed JSON.parse. Change only the root number, leaving
// nested pressure observations, source strings and number spellings intact.
function atPressure(raw, target) {
  if (!Number.isFinite(target) || target < 0) throw Error("Supply a finite, nonnegative pressure in Pa.");
  let depth = 0;
  for (let i = 0; i < raw.length; i++) {
    if (raw[i] === "{" || raw[i] === "[") depth++;
    else if (raw[i] === "}" || raw[i] === "]") depth--;
    else if (raw[i] === '"') {
      const start = i;
      while (++i < raw.length && raw[i] !== '"') if (raw[i] === "\\") i++;
      if (depth !== 1 || json(raw.slice(start, i + 1)) !== "pressure_pa") continue;
      const field = /^\s*:\s*([-+.0-9eE]+)/.exec(raw.slice(i + 1));
      if (!field) continue;
      const end = i + 1 + field[0].length;
      return raw.slice(0, end - field[1].length) + (Object.is(target, -0) ? "-0.0" : String(target)) + raw.slice(end);
    }
  }
  throw Error("The original request needs a numeric pressure_pa target.");
}

function frozenLayerTexts(replay, layers) {
  // Extract the exact frozen selections. Re-encoding via JS would lose signed
  // zero and can change a source digest. Only scan Rust's compact replay.
  const marker = '"layers":[', offset = replay.indexOf(marker);
  let start = offset + marker.length;
  return layers.map(() => {
    if (offset < 0 || replay[start] !== "{") return null;
    let depth = 0, quoted = false, end = start;
    for (; end < replay.length; end++) {
      const c = replay[end];
      if (quoted && c === "\\") end++;
      else if (c === '"') quoted = !quoted;
      else if (!quoted && c === "{") depth++;
      else if (!quoted && c === "}" && --depth === 0) break;
    }
    const source = replay.slice(start, end + 1);
    start = end + 2;
    return source;
  });
}

function inspectSteadyLayers(replay, layers) {
  const cache = new Map();
  return frozenLayerTexts(replay, layers).map((source, i) => {
    if (!source) return null;
    const layer = layers[i];
    if (cache.has(source)) return cache.get(source);
    try {
      const { selection, capabilities } = json(ftx.material_inspect(source));
      if (selection.expected_sha256 !== layer.expected_sha256 || selection.id !== layer.id ||
          selection.allow_estimates !== layer.allow_estimates) return null;
      const checked = { source, storage: capabilities.transient_thermal };
      cache.set(source, checked);
      return checked;
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) throw e;
      return null; // An unavailable inspection must leave the steady evidence usable.
    }
  });
}

function reversedHistory(replay, input) {
  const layers = input.layers;
  if (input.exterior_exchange || input.microclimate_exterior || !Array.isArray(layers) ||
      layers.length < 2 || !layers.every(l => l?.record && l.expected_sha256)) {
    throw Error("Keep a fixed-film history with at least two frozen layers first.");
  }
  // Only the two lists change. Each scalar resistance stays between the same
  // neighbours, including a signed zero. Rust checks the reversed source locks.
  const sources = frozenLayerTexts(replay, layers);
  const start = '{"schema":"ftx-thermal-transient/1","layers":[', join = '],"interface_resistance_m2_k_w":[';
  const prefix = start + sources.join(",") + join;
  const end = replay.indexOf('],"cells_per_layer":', prefix.length);
  const contacts = replay.slice(prefix.length, end).split(",");
  if (end < 0 || !replay.startsWith(prefix) || contacts.length !== layers.length - 1) {
    throw Error("Unexpected layer or contact list in the frozen heating replay.");
  }
  return start + sources.reverse().join(",") + join + contacts.reverse().join(",") + replay.slice(end);
}

function refineThermalHistory(base, files, sensor) {
  const replay = base.replay_request_json, cells = base.model.cells_per_layer;
  const requested = sensor && new Set(sensor.steps);
  const boundary = sensor?.power ?? sensor?.flux;
  const changeKey = sensor?.flux ? "flux_delta_w_m2" : sensor?.power ? "power_delta_w" : "sensor_delta_c";
  return ["time", "space"].map(axis => {
    try {
      // Splice only the controls in Rust's typed replay. Do not round-trip frozen
      // selections or source-bearing exterior observations through JS numbers.
      let request;
      if (axis === "time") {
        const dt = base.step_seconds / 2;
        if (dt * 2 !== base.step_seconds) throw Error("Cannot halve the time step exactly.");
        const tail = replay.lastIndexOf(',"step_seconds":');
        if (tail < 0 || !replay.endsWith(`,"steps":${base.steps},"record_every":${base.record_every}}`)) {
          throw Error("Unexpected thermal replay time controls.");
        }
        request = replay.slice(0, tail) + `,"step_seconds":${dt},"steps":${base.steps * 2},"record_every":${base.record_every * 2}}`;
      } else {
        const marker = `,"cells_per_layer":${cells},"area_m2":`, index = replay.lastIndexOf(marker);
        if (index < 0) throw Error("Unexpected thermal replay cell controls.");
        request = replay.slice(0, index) + `,"cells_per_layer":${cells * 3},"area_m2":` + replay.slice(index + marker.length);
      }
      const raw = ftx.thermal_transient(request), run = json(raw);
      const ratio = axis === "time" ? 1 : 3;
      if (run.schema !== base.schema || typeof run.replay_request_json !== "string" ||
          run.trace.length !== base.trace.length || run.model.cells_per_layer !== cells * ratio ||
          run.step_seconds !== base.step_seconds / (axis === "time" ? 2 : 1)) {
        throw Error("The refined history has incompatible sampling.");
      }
      let peak = null;
      const changes = sensor && Object.fromEntries(sensor.steps.map(step => [step, null]));
      for (let i = 1; i < base.trace.length; ++i) {
        const a = base.trace[i], b = run.trace[i];
        // The final pair may be off the regular sampling cadence.
        const step = i === base.trace.length - 1 ? base.steps : i * base.record_every;
        if (a.time_seconds !== b.time_seconds || b.temperature_c.length !== a.temperature_c.length * ratio) {
          throw Error("Retained times or cell centres do not align.");
        }
        if (boundary && requested.has(step)) {
          if (sensor.flux?.includes("_mean_") && (a.interval_start_seconds !== base.trace[i - 1].time_seconds ||
              b.interval_start_seconds !== a.interval_start_seconds)) {
            throw Error("The heat flux intervals do not align.");
          }
          const delta = b[boundary] - a[boundary];
          if (!Number.isFinite(a[boundary]) || !Number.isFinite(b[boundary]) || !Number.isFinite(delta)) {
            throw Error("Boundary heat difference is not representable.");
          }
          changes[step] = delta;
        }
        for (let j = 0; j < a.temperature_c.length; ++j) {
          // A three-way split keeps the original centre at child 3j + 1.
          const delta = b.temperature_c[j * ratio + (ratio - 1) / 2] - a.temperature_c[j];
          if (!Number.isFinite(delta)) throw Error("Temperature difference is not representable.");
          if (sensor && j + 1 === sensor.cell && requested.has(step)) changes[step] = delta;
          if (!peak || Math.abs(delta) > Math.abs(peak.delta)) peak = { delta, time: a.time_seconds, cell: j + 1 };
        }
      }
      const energy = ["incoming_energy_j", "outgoing_energy_j", "stored_energy_change_j"].map(key => run[key] - base[key]);
      if (!peak || !energy.every(Number.isFinite)) throw Error("No complete finite comparison.");
      files.push(file(`thermal-${axis}-report.json`, raw), file(`thermal-${axis}-replay.json`, run.replay_request_json));
      return { axis, step: run.step_seconds, cells: run.model.cells_per_layer, peak, energy,
        ...(changes ? { [changeKey]: changes } : {}) };
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) throw e;
      return { axis, refusal: String(e.message || e) };
    }
  });
}
self.onmessage = async ({ data: msg }) => {
  await ready;
  if (failure) return postMessage({ type: "error", request: msg.request, message: String(failure.message || failure), fatal: true });
  active = msg.request;
  try {
    budget(msg);
    if (msg.measurementSources !== undefined) {
      if (msg.measurementConsent !== true) throw Error("Associate additional measurements with this same wearer explicitly.");
      if (!["exports", "fold", "scenario", "bodyCheck"].includes(msg.type) && !(msg.type === "study" && msg.onBody)) {
        throw Error("Additional measurements require a consumer using the selected body evidence.");
      }
      if (typeof msg.measurementSources !== "string") throw Error("Additional measurements must be original JSON text strings.");
      if (typeof ftx.measurement_file !== "function") throw Error("Rebuild web/pkg: missing shared measurement fusion.");
      const pose = msg.measurementPose;
      if (pose !== undefined && (!pose || typeof pose !== "object" || Array.isArray(pose) ||
          Object.keys(pose).some(key => !["arm_abduction_deg", "arm_pose", "legs", "leg_fraction", "hip_abduction_deg", "skinning", "hand_collider", "foot_collider", "hand_pose", "thumb_pose"].includes(key)) ||
          !["arm_abduction_deg", "legs", "leg_fraction"].every(key => Object.hasOwn(pose, key)) ||
          !Number.isFinite(pose.arm_abduction_deg) || pose.arm_abduction_deg < 0 || pose.arm_abduction_deg > 180 ||
          !["standing", "seated", "squat"].includes(pose.legs) || !Number.isFinite(pose.leg_fraction) ||
          pose.leg_fraction < 0 || pose.leg_fraction > 1 ||
          (Object.hasOwn(pose, "hip_abduction_deg") && (!Number.isFinite(pose.hip_abduction_deg) || Math.abs(pose.hip_abduction_deg) > 180)) ||
          (Object.hasOwn(pose, "skinning") && !["lbs", "dqs"].includes(pose.skinning)) ||
          (Object.hasOwn(pose, "hand_collider") && !["convex", "wrist", "palm", "knuckle", "full"].includes(pose.hand_collider)) ||
          (Object.hasOwn(pose, "foot_collider") && !["convex", "ankle"].includes(pose.foot_collider)) ||
          (Object.hasOwn(pose, "hand_pose") && !["open", "tucked"].includes(pose.hand_pose)) ||
          msg.measurementAcceptedFit !== undefined)) {
        throw Error("Supplemental tape-fit preview pose must contain valid arm, leg, skinning, hand-collider, foot-collider, hand-pose and thumb-pose settings without an accepted-fit source.");
      }
      if (pose !== undefined && Object.hasOwn(pose, "thumb_pose")) checkedThumbPose(pose.thumb_pose);
      if (pose !== undefined && Object.hasOwn(pose, "arm_pose")) checkedArmPose(pose.arm_pose);
      if (msg.measurementAcceptedFit !== undefined &&
          (!Number.isFinite(msg.measurementArmDeg) || msg.measurementArmDeg < 0 || msg.measurementArmDeg > 180)) {
        throw Error("Supplemental accepted-fit replay requires a finite arm angle from 0 to 180 degrees.");
      }
      const acceptedPose = msg.measurementAcceptedPose;
      if (acceptedPose !== undefined) {
        const keys = acceptedPose && typeof acceptedPose === "object" && !Array.isArray(acceptedPose) ? Object.keys(acceptedPose) : null;
        if (!keys || !keys.length || keys.some(key => !["arm_pose", "legs", "leg_fraction", "hip_abduction_deg", "skinning", "hand_collider", "foot_collider", "hand_pose", "thumb_pose"].includes(key)) ||
            msg.measurementAcceptedFit === undefined || pose !== undefined ||
            (Object.hasOwn(acceptedPose, "legs") && !["standing", "seated", "squat"].includes(acceptedPose.legs)) ||
            (Object.hasOwn(acceptedPose, "leg_fraction") && (!Number.isFinite(acceptedPose.leg_fraction) || acceptedPose.leg_fraction < 0 || acceptedPose.leg_fraction > 1)) ||
            (Object.hasOwn(acceptedPose, "hip_abduction_deg") && (!Number.isFinite(acceptedPose.hip_abduction_deg) || Math.abs(acceptedPose.hip_abduction_deg) > 180)) ||
            (Object.hasOwn(acceptedPose, "skinning") && !["lbs", "dqs"].includes(acceptedPose.skinning)) ||
            (Object.hasOwn(acceptedPose, "hand_collider") && !["convex", "wrist", "palm", "knuckle", "full"].includes(acceptedPose.hand_collider)) ||
            (Object.hasOwn(acceptedPose, "foot_collider") && !["convex", "ankle"].includes(acceptedPose.foot_collider)) ||
            (Object.hasOwn(acceptedPose, "hand_pose") && !["open", "tucked"].includes(acceptedPose.hand_pose))) {
          throw Error("Supplemental accepted-fit pose requires an accepted body-fit source and valid leg, skinning, hand-collider, foot-collider, hand-pose and thumb-pose settings.");
        }
        if (Object.hasOwn(acceptedPose, "thumb_pose")) checkedThumbPose(acceptedPose.thumb_pose);
        if (Object.hasOwn(acceptedPose, "arm_pose")) checkedArmPose(acceptedPose.arm_pose);
      }
      const primary = msg.measurementPrimary ?? msg.measurements;
      json(primary); // Validate without reserializing full-width input numbers.
      const merged = ftx.measurement_file(`{"mode":"file","measurements":${primary},"supplemental_measurements":${msg.measurementSources},"supplemental_same_wearer":true}`, msg.today || "1970-01-01");
      // Separate body requests never enter fusion. Keep pose outside the merged evidence document.
      msg.measurements = pose !== undefined ? `{"schema":"ftx-scenario-body/1","measurements":${merged},${JSON.stringify(pose).slice(1)}` :
        msg.measurementAcceptedFit === undefined ? merged :
        `{"schema":"ftx-scenario-body/1","measurements":${merged},"accepted_body_fit":${msg.measurementAcceptedFit},"arm_abduction_deg":${msg.measurementArmDeg}${acceptedPose !== undefined ? "," + JSON.stringify(acceptedPose).slice(1) : "}"}`;
    }
    if (msg.outfit) {
      if (typeof msg.outfit.request_json !== "string" || typeof msg.outfit.composition_json !== "string") throw Error("The original outfit request and composition receipt are required.");
      if (msg.type === "fold" && !(msg.selfContactMm > 0)) throw Error("Joint outfits require cloth-cloth self-contact.");
      if (msg.type === "scenario") {
        const request = json(msg.scenarioRequest);
        const scenarios = request.schema === "ftx-drape-scenario-matrix/1" ? request.cases?.map(c => c.scenario) : [request];
        if (!scenarios?.length || scenarios.some(s => !s?.options?.self_contact)) {
          throw Error("Joint outfit scenarios require explicit options.self_contact in every case; no cross-garment contact is inferred.");
        }
      }
    }
    let result, files = [], viewer = null, picture = null, raw, reportText = null, refinements, inspectedLayers;
    switch (msg.type) {
      case "garmentcode": {
        if (typeof ftx.import_garmentcode !== "function") throw Error("Rebuild web/pkg: missing GarmentCode import engine.");
        if (typeof msg.source !== "string" || (msg.annotations !== undefined && typeof msg.annotations !== "string")) {
          throw Error("GarmentCode import needs original source and optional annotation text.");
        }
        for (const input of [msg.source, msg.annotations]) {
          if (input !== undefined && new TextEncoder().encode(input).byteLength > 4 * 1024 * 1024) throw Error("Each GarmentCode input is limited to 4 MiB.");
        }
        raw = ftx.import_garmentcode(msg.source, msg.annotations); result = json(raw);
        if (typeof result.pattern_json !== "string" || typeof result.report_json !== "string" ||
            result.report?.schema !== "ftx-garmentcode-import/1" || result.report.status !== "REVIEW_REQUIRED" ||
            result.pattern?.schema !== "fabric-pattern/1") throw Error("Rebuild web/pkg: incomplete source-preserving GarmentCode import result.");
        const pattern = json(result.pattern_json), report = json(result.report_json);
        if (pattern.schema !== "fabric-pattern/1" || report.schema !== "ftx-garmentcode-import/1" ||
            report.status !== "REVIEW_REQUIRED" || pattern.meta?.import?.status !== "REVIEW_REQUIRED" ||
            pattern.meta.import.source_sha256 !== report.source_sha256 ||
            pattern.meta.import.annotations_sha256 !== report.annotations_sha256) throw Error("GarmentCode pattern and review source identities disagree.");
        if (report.fit_spec != null && typeof result.fit_spec_json !== "string") throw Error("Rebuild web/pkg: missing exact imported fit specification.");
        if (typeof result.fit_spec_json === "string" && (report.fit_spec == null || json(result.fit_spec_json).schema !== "fabric-fit/1")) {
          throw Error("GarmentCode import returned an inconsistent fit specification.");
        }
        result.pattern = pattern; result.report = report;
        files = [file("garmentcode-source.json", msg.source), file("garmentcode-pattern.json", result.pattern_json),
          file("garmentcode-import.json", result.report_json)];
        if (msg.annotations !== undefined) files.push(file("garmentcode-annotations.json", msg.annotations));
        if (typeof result.fit_spec_json === "string") files.push(file("garmentcode-fit-spec.json", result.fit_spec_json));
        break;
      }
      case "outfit": {
        if (typeof ftx.material_outfit_prepare !== "function") throw Error("Rebuild web/pkg: missing joint outfit preparation.");
        raw = ftx.material_outfit_prepare(msg.outfitRequest); result = json(raw);
        if (typeof result.pattern_json !== "string" || typeof result.request_json !== "string" ||
            typeof result.composition_json !== "string" || result.self_contact_required !== true) throw Error("Rebuild web/pkg: incomplete outfit source bridge.");
        files = [file("outfit-request.json", result.request_json), file("outfit-pattern.json", result.pattern_json),
          file("outfit-composition.json", result.composition_json)];
        break;
      }
      case "catalog": result = json(ftx.material_catalog(msg.query)); break;
      case "inspect": result = json(ftx.material_inspect(msg.selection)); break;
      case "thermalSteady": {
        if (json(msg.steadyRequest)?.schema !== "ftx-thermal-steady/1") throw Error("Choose an ftx-thermal-steady/1 stack request or frozen replay.");
        if (typeof ftx.thermal_steady !== "function") throw Error("Rebuild web/pkg: missing steady thermal engine.");
        raw = ftx.thermal_steady(msg.steadyRequest); result = json(raw);
        // Rust emits compact, sorted JSON. Keep the exact nested request bytes, including
        // signed zeroes and decimal spellings covered by the request digest.
        const key = '"request":', start = raw.indexOf(key), end = raw.lastIndexOf(',"request_sha256":');
        if (result.schema !== "ftx-thermal-steady-result/1" || start < 0 || end <= start ||
            !result.request?.layers?.length || !result.request.layers.every(layer => layer.record && layer.expected_sha256) ||
            !result.request_sha256) throw Error("Rebuild web/pkg: incomplete frozen steady heat result.");
        const replay = raw.slice(start + key.length, end);
        if (json(replay).schema !== "ftx-thermal-steady/1") throw Error("Missing steady heat replay.");
        inspectedLayers = inspectSteadyLayers(replay, result.request.layers);
        files = [file("thermal-steady-report.json", raw), file("thermal-steady-request.json", msg.steadyRequest),
          file("thermal-steady-replay.json", replay)];
        break;
      }
      case "thermalPoint": {
        if (typeof ftx.thermal_at !== "function" || typeof ftx.material_inspect !== "function") throw Error("Rebuild web/pkg: missing material temperature engine.");
        if (!Number.isFinite(msg.temperatureC)) throw Error("Supply a finite material temperature in degrees Celsius.");
        raw = ftx.thermal_at(msg.selection, msg.temperatureC); result = json(raw);
        const inspection = json(ftx.material_inspect(msg.selection));
        if (result.schema !== "ftx-thermal-point/1" || typeof inspection.selection_json !== "string") throw Error("Rebuild web/pkg: incomplete material temperature result.");
        const frozen = json(inspection.selection_json), hash = result.selection?.expected_sha256;
        if (typeof hash !== "string" || !hash || frozen.expected_sha256 !== hash || result.material?.sha256 !== hash) throw Error("Material temperature and frozen selection source identities disagree.");
        files = [file("thermal-point-report.json", raw), file("thermal-point-source-selection.json", msg.selection),
          file("thermal-point-frozen-selection.json", inspection.selection_json)];
        break;
      }
      case "thermalHistory": {
        const input = json(msg.thermalRequest);
        if (input.schema !== "ftx-thermal-transient/1") throw Error("Choose an ftx-thermal-transient/1 dry heating or cooling request.");
        if (typeof ftx.thermal_transient !== "function") throw Error("Rebuild web/pkg: missing dry transient thermal engine.");
        const request = msg.reverseThermalLayers ? reversedHistory(msg.thermalRequest, input) : msg.thermalRequest;
        raw = ftx.thermal_transient(request); result = json(raw);
        if (result.schema !== "ftx-thermal-transient-report/1" || typeof result.replay_request_json !== "string") throw Error("Rebuild web/pkg: missing frozen dry thermal replay.");
        files = [file("thermal-history-report.json", raw), file("thermal-history-request.json", request),
          file("thermal-history-replay.json", result.replay_request_json)];
        if (msg.refine === true) refinements = refineThermalHistory(result, files, msg.sensor);
        break;
      }
      case "treatment": {
        const schema = json(msg.treatmentRequest).schema;
        if (schema === "ftx-pattern-treatment/1") {
          if (typeof msg.pattern !== "string") throw Error("Load a pattern with the exact BEFORE material selections first.");
          if (typeof ftx.material_treatment_pattern !== "function") throw Error("Rebuild web/pkg: missing pattern treatment engine.");
          raw = ftx.material_treatment_pattern(msg.pattern, msg.treatmentRequest); result = json(raw);
          if (typeof result.pattern_json !== "string" || typeof result.source_pattern_json !== "string" ||
              typeof result.frozen_request_json !== "string") throw Error("Rebuild web/pkg: incomplete frozen treatment result.");
          files = [file("treatment-report.json", raw), file("treatment-source-pattern.json", result.source_pattern_json),
            file("treatment-request.json", result.frozen_request_json), file(`${result.mode}-pattern.json`, result.pattern_json)];
        } else if (schema === "ftx-material-treatment/1") {
          if (typeof ftx.material_treatment !== "function") throw Error("Rebuild web/pkg: missing material treatment engine.");
          raw = ftx.material_treatment(msg.treatmentRequest); result = json(raw);
          if (typeof result.before_selection_json !== "string" || typeof result.after_selection_json !== "string") {
            throw Error("Rebuild web/pkg: missing frozen treatment selections.");
          }
          files = [file("treatment-report.json", raw), file("treatment-request.json", msg.treatmentRequest),
            file("before-treatment-selection.json", result.before_selection_json), file("after-treatment-selection.json", result.after_selection_json)];
        } else throw Error("Choose a material treatment or pattern treatment request.");
        break;
      }
      case "vapor": {
        const schema = json(msg.vaporRequest).schema;
        const engine = schema === "ftx-vapor-coverage-history/1" ? "thermal_vapor_coverage_history" :
          schema === "ftx-vapor-coverage/1" ? "thermal_vapor_coverage" :
            schema === "ftx-vapor-stack/1" ? "thermal_vapor" : null;
        if (!engine) throw Error("Choose a vapor stack, layered coverage request or moving-coverage history replay.");
        if (typeof ftx[engine] !== "function") throw Error("Rebuild web/pkg: missing requested vapor engine.");
        raw = ftx[engine](msg.vaporRequest); result = json(raw);
        if (typeof result.replay_request_json !== "string") throw Error("Rebuild web/pkg: missing frozen vapor replay request.");
        files = [file("vapor-report.json", raw), file("vapor-request.json", msg.vaporRequest),
          file("vapor-replay-request.json", result.replay_request_json)];
        break;
      }
      case "linearizeOrigin": {
        if (typeof ftx.material_linearize_origin !== "function") throw Error("Rebuild web/pkg: missing bounded origin-membrane engine.");
        raw = ftx.material_linearize_origin(msg.originRequest); result = json(raw);
        if (typeof result.selection_json !== "string") throw Error("Rebuild web/pkg: missing exact origin-membrane selection bridge.");
        result.inspection = json(ftx.material_inspect(result.selection_json));
        files = [file("origin-membrane-report.json", raw), file("origin-membrane-selection.json", result.selection_json),
          file("origin-membrane-request.json", msg.originRequest)];
        break;
      }
      case "pressure": {
        const schema = json(msg.compressionRequest).schema;
        if (msg.pressurePa !== undefined && schema !== "ftx-material-compression/1") {
          throw Error("Choose another pressure only for a single material.");
        }
        const history = ["ftx-compressed-thermal-history/1", "ftx-compressed-thermal-history/2", "ftx-compressed-thermal-history/3"].includes(schema);
        if (history || schema === "ftx-compression-stack/1") {
          if (typeof msg.compressionLayer !== "string" || !msg.compressionLayer.trim()) throw Error("Name the stack layer to inspect and assign; no layer is selected automatically.");
          const prepare = history ? ftx.thermal_compression_history : ftx.material_compression_stack;
          if (typeof prepare !== "function") throw Error("Rebuild web/pkg: missing compression stack/history engine.");
          raw = prepare(msg.compressionRequest); result = json(raw);
          const layers = history ? result.final_compression.layers : result.layers;
          const chosen = layers.find(layer => layer.id === msg.compressionLayer);
          if (!chosen) throw Error("The requested stack layer ID is not in this result.");
          if (layers.some(layer => typeof layer.conditioned?.selection_json !== "string")) throw Error("Rebuild web/pkg: missing frozen stack selections.");
          // Keep the exact Rust selection bytes. Layer IDs are display text, never download paths.
          result.chosen_layer_id = chosen.id;
          result.selection = chosen.conditioned.selection;
          result.selection_json = chosen.conditioned.selection_json;
          result.inspection = json(ftx.material_inspect(result.selection_json));
          files = [file(history ? "compression-thermal-report.json" : "compression-stack-report.json", raw),
            file("compression-request.json", msg.compressionRequest),
            ...layers.map((layer, i) => file(`compression-layer-${i + 1}-selection.json`, layer.conditioned.selection_json))];
          break;
        }
        if (msg.compressionLayer) throw Error("A layer ID is only valid for a compression stack or heat history.");
        const request = msg.pressurePa === undefined ? msg.compressionRequest : atPressure(msg.compressionRequest, msg.pressurePa);
        raw = ftx.material_pressure_condition(request); result = json(raw);
        if (typeof result.selection_json !== "string") throw Error("Rebuild web/pkg: missing pressure-conditioned selection bridge.");
        result.inspection = json(ftx.material_inspect(result.selection_json));
        files = [file("pressure-conditioned-material.json", raw),
          file("pressure-conditioned-selection.json", result.selection_json),
          file("compression-request.json", request)];
        break;
      }
      case "calibrate": {
        const identify = ({ nonlinear: ftx.material_calibrate_nonlinear,
          linear: ftx.material_calibrate_linear,
          bending: ftx.material_calibrate_bending,
          friction_pair: ftx.material_calibrate_friction,
          friction_self: ftx.material_calibrate_friction,
          friction_body: ftx.material_calibrate_friction,
          relaxation: ftx.material_calibrate_relaxation,
          membrane_plasticity: ftx.material_calibrate_membrane_plasticity,
          clamped_strip: ftx.material_calibrate_strip })[msg.calibrationMode];
        if (!["linear", "bending", "friction_pair", "friction_self", "friction_body", "nonlinear", "relaxation", "membrane_plasticity", "clamped_strip"].includes(msg.calibrationMode)) throw Error("Choose the response to identify.");
        if (typeof identify !== "function") throw Error("Rebuild web/pkg: missing material calibration engine.");
        if (typeof msg.allowEstimates !== "boolean") throw Error("Declare admission of fitted estimates explicitly.");
        const frictionTarget = { friction_pair: "pair", friction_self: "self_contact", friction_body: "body" }[msg.calibrationMode];
        if (frictionTarget && json(msg.calibrationRequest).target?.kind !== frictionTarget) {
          throw Error(`The selected friction response requires target.kind ${frictionTarget}.`);
        }
        raw = identify(msg.calibrationRequest, msg.allowEstimates); result = json(raw);
        if (frictionTarget === "pair") {
          if (result.binding?.kind !== "interface" || typeof result.binding_json !== "string" ||
              typeof result.interface_json !== "string" || result.selection !== null ||
              result.selection_json !== null || result.material !== null ||
              result.calibration?.schema !== "ftx-friction-calibration-report/1" ||
              result.readiness?.scope !== "interface_only" || !Array.isArray(result.readiness.sheets)) {
            throw Error("Rebuild web/pkg: pair friction needs exact interface evidence and cannot replace a material selection.");
          }
          files = [file("material-calibration.json", raw), file("calibrated-interface.json", result.interface_json),
            file("friction-binding.json", result.binding_json), file("calibration-input.json", msg.calibrationRequest)];
          break;
        }
        if ((result.calibration?.schema === "ftx-membrane-plasticity-calibration-report/1" && result.calibration.status !== "ACCEPTED") ||
            (result.calibration?.schema === "ftx-strip-calibration-report/1" && !result.calibration.accepted)) {
          if (result.selection !== null || result.selection_json !== null || result.material !== null) {
            throw Error("Unresolved material identification cannot publish a selection.");
          }
          files = [file("material-calibration.json", raw), file("calibration-input.json", msg.calibrationRequest)];
          break;
        }
        if (result.comparison?.schema === "ftx-relaxation-model-comparison-report/1" && result.comparison.status !== "ACCEPTED") {
          if (result.selection_json !== null || result.calibration !== null) throw Error("Unresolved model comparison cannot publish a selection.");
          files = [file("material-calibration.json", raw), file("calibration-input.json", msg.calibrationRequest)];
          break;
        }
        if (typeof result.selection_json !== "string" || !result.material?.capabilities) {
          throw Error("Rebuild web/pkg: missing calibrated selection and capability bridge.");
        }
        if (frictionTarget && (result.binding?.kind !== "material" || typeof result.binding_json !== "string" || result.interface_json !== null)) {
          throw Error("Rebuild web/pkg: same-material and body friction need the material binding bridge.");
        }
        files = [file("material-calibration.json", raw), file("calibrated-selection.json", result.selection_json),
          ...(frictionTarget ? [file("friction-binding.json", result.binding_json)] : []),
          file("calibration-input.json", msg.calibrationRequest)];
        break;
      }
      case "elasticTargets": {
        if (typeof ftx.material_elastic_targets !== "function") throw Error("Rebuild web/pkg: missing authored elastic casing inventory.");
        raw = ftx.material_elastic_targets(msg.pattern); result = json(raw);
        if (result.schema !== "ftx-material-elastic-targets/1" || !Array.isArray(result.targets) ||
            result.targets.length > 64 || result.targets.some(target => typeof target.instance !== "string" || !target.instance.trim()) ||
            new Set(result.targets.map(target => target.instance)).size !== result.targets.length) {
          throw Error("Rebuild web/pkg: incomplete authored elastic casing inventory.");
        }
        break;
      }
      case "stageElastic": {
        if (typeof ftx.material_stage_elastic !== "function") throw Error("Rebuild web/pkg: missing finished elastic band staging.");
        raw = ftx.material_stage_elastic(msg.pattern, msg.changes, msg.selection, msg.targets); result = json(raw);
        const casings = typeof result.elastic_casings_json === "string" ? json(result.elastic_casings_json) : null;
        if (result.schema !== "ftx-staged-material-elastic/1" || typeof result.changes_json !== "string" ||
            !casings || typeof casings !== "object" || Array.isArray(casings) ||
            !Object.keys(casings).length || Object.keys(casings).length > 64 || !result.binding || result.geometry_changed !== false) {
          throw Error("Rebuild web/pkg: incomplete staged elastic band result.");
        }
        break;
      }
      case "stageInterface": {
        if (typeof ftx.material_stage_interface !== "function") throw Error("Rebuild web/pkg: missing source-bound interface staging.");
        if (typeof msg.replaceExisting !== "boolean") throw Error("Declare replacement of an existing contact pair explicitly.");
        raw = ftx.material_stage_interface(msg.pattern, msg.changes, msg.interfaceJson, msg.replaceExisting); result = json(raw);
        if (typeof result.interfaces_json !== "string" || typeof result.changes_json !== "string" ||
            !Array.isArray(json(result.interfaces_json))) throw Error("Rebuild web/pkg: incomplete staged interface result.");
        break;
      }
      case "stripAcquisition":
      case "stripExperiment":
      case "stripHistory":
      case "cylinderExperiment":
      case "stripFit":
      case "cylinderFit": {
        const api = ({ stripAcquisition: ftx.material_strip_acquisition,
          stripExperiment: ftx.material_strip_experiment, stripHistory: ftx.material_strip_history,
          cylinderExperiment: ftx.material_cylinder_experiment,
          stripFit: ftx.material_calibrate_strip,
          cylinderFit: ftx.material_calibrate_cylinder })[msg.type];
        if (typeof api !== "function") throw Error("Rebuild web/pkg: missing clamped-strip or cylinder engine.");
        // The dedicated request owns its output-estimate permission as well as observation
        // consent. Pass that explicit policy to the shared public calibration API without
        // rewriting the original bytes or converting grip extension to local strain.
        if (msg.type === "stripFit" || msg.type === "cylinderFit") {
          const input = json(msg.stripRequest);
          const allowEstimates = input.allow_estimates === undefined ? false : input.allow_estimates;
          if (typeof allowEstimates !== "boolean") throw Error("Declare allow_estimates as a boolean.");
          raw = api(msg.stripRequest, allowEstimates);
        } else raw = api(msg.stripRequest);
        result = json(raw);
        const stem = ({ stripAcquisition: "strip-acquisition", stripExperiment: "strip-experiment",
          stripHistory: "strip-history", cylinderExperiment: "cylinder-experiment",
          stripFit: "strip-calibration", cylinderFit: "cylinder-calibration" })[msg.type];
        files = [file(`${stem}-report.json`, raw), file(`${stem}-input.json`, msg.stripRequest)];
        if (msg.type === "stripHistory" || msg.type === "cylinderExperiment") {
          if (typeof result.replay_request_json !== "string") throw Error(`Rebuild web/pkg: missing frozen ${stem} replay.`);
          files.push(file(`${stem}-replay.json`, result.replay_request_json));
        }
        if (msg.type === "stripFit") {
          if (result.calibration?.schema !== "ftx-strip-calibration-report/1" || typeof result.calibration.accepted !== "boolean") {
            throw Error("Rebuild web/pkg: incomplete strip calibration decision.");
          }
          if (result.calibration.accepted) {
            if (typeof result.selection_json !== "string" || !result.selection || !result.material?.capabilities) {
              throw Error("Rebuild web/pkg: missing accepted strip selection bridge.");
            }
            files.push(file("strip-calibrated-selection.json", result.selection_json));
          } else if (result.selection !== null || result.selection_json !== null || result.material !== null) {
            throw Error("Rejected strip identification cannot publish a selection.");
          }
        }
        if (msg.type === "cylinderFit") {
          const expectedSchema = {
            "ftx-cylinder-calibration/1": "ftx-cylinder-calibration-report/1",
            "ftx-cylinder-calibration/2": "ftx-cylinder-calibration-report/2",
            "ftx-cylinder-calibration/3": "ftx-cylinder-calibration-report/3",
            "ftx-cylinder-calibration/4": "ftx-cylinder-calibration-report/4",
            "ftx-cylinder-calibration/5": "ftx-cylinder-calibration-report/5",
            "ftx-cylinder-calibration/6": "ftx-cylinder-calibration-report/6"
          }[json(msg.stripRequest).schema];
          if (!expectedSchema || result.calibration?.schema !== expectedSchema || typeof result.calibration.accepted !== "boolean") {
            throw Error("Rebuild web/pkg: cylinder calibration decision does not match the requested model.");
          }
          if (result.calibration.accepted) {
            if (typeof result.selection_json !== "string" || !result.selection || !result.material?.capabilities) {
              throw Error("Rebuild web/pkg: missing accepted cylinder selection bridge.");
            }
            files.push(file("cylinder-calibrated-selection.json", result.selection_json));
          } else if (result.selection !== null || result.selection_json !== null || result.material !== null) {
            throw Error("Rejected cylinder identification cannot publish a selection.");
          }
        }
        break;
      }
      case "benchKit": {
        if (typeof ftx.material_bench_kit !== "function") throw Error("Rebuild web/pkg: missing material_bench_kit.");
        raw = ftx.material_bench_kit(msg.benchRequest);
        result = json(raw);
        if (json(msg.benchRequest).preset === "plan-25-trio") {
          const { download, ...manifest } = result;
          const expected = new Set(["binder_manifest.json", ...["woven_linen", "bovine_leather", "performance_knit"].flatMap(key =>
            ["worksheet.json", "gauge_checklist.svg", "observations_template.json", "fisher_design_certificate.json"].map(name => `${key}/${name}`))]);
          if (manifest.schema !== "ftx-bench-trio-binder/1" || manifest.archetype_count !== 3 ||
              !Array.isArray(download?.files) || download.files.length !== expected.size ||
              typeof download.archive_base64 !== "string" || !download.archive_base64 ||
              typeof download.archive_sha256 !== "string") {
            throw Error("Rebuild web/pkg: missing complete three-material bench binder.");
          }
          for (const entry of download.files) {
            if (!expected.delete(entry.name) || typeof entry.text !== "string") {
              throw Error("Incomplete bench binder: a worksheet, checklist, observations template or certificate is missing.");
            }
          }
          const archive = Uint8Array.from(atob(download.archive_base64), byte => byte.charCodeAt(0));
          files = [{ name: "plan-25-trio-bench-kit.zip", bytes: archive, mime: "application/zip" },
            ...download.files.map(entry => file(entry.name, entry.text, entry.name.endsWith(".svg") ? "image/svg+xml" : "application/json"))];
          result = { ...manifest, archive_sha256: download.archive_sha256 };
          break;
        }
        files = [
          file("bench-kit-worksheet.json", raw),
          file("bench-kit-checklist.svg", result.gauge_checklist_svg, "image/svg+xml"),
          file("bench-observations-template.json", JSON.stringify(result.observation_template, null, 2)),
          file("bench-kit-request.json", msg.benchRequest),
        ];
        if (msg.layout) {
          try { result.layout = benchLayout(result, msg.layout, files); }
          catch (e) {
            if (e instanceof WebAssembly.RuntimeError) throw e;
            result.layoutRefusal = String(e.message || e);
          }
        }
        break;
      }
      case "benchCheckDesign": {
        if (typeof ftx.material_bench_check_design !== "function") throw Error("Rebuild web/pkg: missing material_bench_check_design.");
        raw = ftx.material_bench_check_design(msg.benchRequest);
        result = json(raw);
        files = [file("bench-doe-report.json", raw), file("bench-doe-input.json", msg.benchRequest)];
        break;
      }
      case "benchTrio":
        ({ result, files } = benchTrio(msg));
        break;
      case "benchIngest": {
        if (typeof ftx.material_bench_ingest !== "function") throw Error("Rebuild web/pkg: missing material_bench_ingest.");
        raw = ftx.material_bench_ingest(msg.benchRequest);
        result = json(raw);
        files = [file("bench-ingest-report.json", raw), file("bench-observations-input.json", msg.benchRequest)];
        if (typeof result.selection_json === "string") {
          const kind = result.report?.synthetic_lab_only ? "synthetic" :
            result.report?.real_specimen_qualified === true ? "measured" : "unqualified";
          files.push(file(`bench-${kind}-selection.json`, result.selection_json));
        }
        if (msg.benchPartner !== undefined) {
          result.benchInterface = benchContact(msg, result.report);
          files.push(file("bench-partner-selection.json", msg.benchPartner),
            file("bench-interface.json", result.benchInterface));
        }
        break;
      }
      case "screen":
        raw = ftx.material_screen(msg.screenRequest); result = json(raw);
        files = [file("material-screen.json", raw), file("screen-request.json", msg.screenRequest)];
        break;
      case "study":
        if (msg.onBody !== undefined && typeof msg.onBody !== "boolean") throw Error("Declare selected-body manufacturing as a boolean.");
        if (msg.onBody) {
          if (typeof ftx.material_study_on_body !== "function") throw Error("Rebuild web/pkg: missing selected-body manufacturing.");
          const model = new ftx.WebBody(new Uint8Array(msg.bytes));
          try { raw = ftx.material_study_on_body(model, msg.pattern, msg.studyRequest, msg.measurements); }
          finally { model.free(); }
        } else raw = ftx.material_study(msg.pattern, msg.studyRequest);
        result = json(raw);
        files = [file(result.schema === "ftx-design-study-report/1" ? "design-study.json" : "material-study.json", raw), file("original-pattern.json", msg.pattern),
          file("study-request.json", msg.studyRequest)];
        if (msg.onBody) files.push(file("body-input.json", msg.measurements));
        break;
      case "scenario": {
        const needsNedo = scenarioNeedsNedo(msg.scenarioRequest);
        if (needsNedo) {
          if (msg.nedoWeights == null) {
            throw Error("Load a local .ftxnedo or .nedo NeDO weights file before running a NeDO scenario study.");
          }
          if (typeof ftx.material_scenario_study_with_nedo !== "function") {
            throw Error("Rebuild web/pkg via ./tools/build_web.sh: missing material_scenario_study_with_nedo.");
          }
        } else if (msg.nedoWeights != null) {
          throw Error("NeDO weights require a scenario with options.newton_strategy set to nedo.");
        }
        // A new handle for every invocation: no previous alternative's body or cloth state.
        const model = new ftx.WebBody(new Uint8Array(msg.bytes));
        try {
          raw = needsNedo
            ? ftx.material_scenario_study_with_nedo(model, msg.pattern, msg.studyRequest, msg.scenarioRequest, msg.measurements, checkedNedoBytes(msg.nedoWeights))
            : ftx.material_scenario_study(model, msg.pattern, msg.studyRequest, msg.scenarioRequest, msg.measurements);
          result = json(raw);
        } finally { model.free(); }
        // Save original JSON text, not the display objects: number spellings participate in locks.
        // The large local model stays with its owner; the report identifies its exact source hash.
        const reportName = {
          "ftx-design-scenario-matrix-study/1": "design-scenario-matrix-study.json",
          "ftx-design-scenario-study/1": "design-scenario-study.json",
          "ftx-material-scenario-matrix-study/1": "material-scenario-matrix-study.json"
        }[result.schema] || "material-scenario-study.json";
        files = [file(reportName, raw), file("original-pattern.json", msg.pattern),
          file("study-request.json", msg.studyRequest), file("scenario-request.json", msg.scenarioRequest),
          file("body-input.json", msg.measurements)];
        break;
      }
      case "bind":
        raw = ftx.material_bind(msg.pattern, msg.changes); result = json(raw);
        if (typeof result.pattern_json !== "string") throw Error("Rebuild web/pkg: missing lossless material pattern bridge.");
        files = [file("pattern.json", result.pattern_json), file("material-bindings.json", raw),
          file("material-changes.json", msg.changes), file("original-pattern.json", msg.pattern)];
        break;
      case "bodyCheck": {
        if (typeof ftx.inspect_body !== "function") throw Error("Rebuild web/pkg: missing body-target check.");
        if (typeof msg.measurements !== "string" || new TextEncoder().encode(msg.measurements).byteLength > 16 * 1024 * 1024) {
          throw Error("Body-check measurements must be JSON text of at most 16 MiB.");
        }
        if (msg.bodyFit != null) {
          if (typeof msg.bodyFit !== "string" || new TextEncoder().encode(msg.bodyFit).byteLength > 16 * 1024 * 1024) {
            throw Error("Accepted body-fit report must be JSON text of at most 16 MiB.");
          }
          if (msg.bodyFitConsent !== true) throw Error("Associate the accepted fit with this wearer before checking.");
        }
        const model = new ftx.WebBody(new Uint8Array(msg.bytes));
        try { raw = ftx.inspect_body(model, msg.measurements, msg.bodyFit ?? undefined); }
        finally { model.free(); }
        result = json(raw);
        if (result.schema !== "ftx-body-check/1" || result.cloth_simulated !== false || !result.body) throw Error("Incomplete body check; no current result published.");
        files = [file("body_check.json", raw), file("measurements.json", msg.measurements)];
        if (result.model_fit_measurements) files.push(file("model_fit_measurements.json", result.model_fit_measurements));
        if (msg.bodyFit != null) files.push(file("body_fit.json", msg.bodyFit));
        break;
      }
      case "fold": {
        const imported = msg.bodyFit != null;
        if (imported) {
          if (typeof msg.bodyFit !== "string" || new TextEncoder().encode(msg.bodyFit).byteLength > 16 * 1024 * 1024) {
            throw Error("Accepted body-fit report must be JSON text of at most 16 MiB.");
          }
          if (msg.bodyFitConsent !== true) throw Error("Associate the accepted fit with this wearer before draping.");
        }
        const skinning = msg.skinning ?? "lbs";
        if (!["lbs", "dqs"].includes(skinning)) throw Error("Choose lbs or dqs skinning.");
        const handCollider = msg.handCollider ?? "convex";
        if (!["convex", "wrist", "palm", "knuckle", "full"].includes(handCollider)) throw Error("Choose convex, wrist, palm, knuckle or full hand collider.");
        const footCollider = msg.footCollider ?? "convex";
        if (!["convex", "ankle"].includes(footCollider)) throw Error("Choose convex or ankle foot collider.");
        const handPose = msg.handPose ?? "open";
        if (!["open", "tucked"].includes(handPose)) throw Error("Choose open or tucked hand pose.");
        const settings = { self_contact_mm: msg.selfContactMm ?? 0, two_start: msg.twoStart ?? false,
          arm_abduction_deg: !imported && msg.armDeg === undefined ? 35 : msg.armDeg, legs: msg.legs ?? "standing",
          leg_fraction: msg.legFraction ?? 1, max_settle_steps: msg.maxSettleSteps ?? 0,
          ...(skinning !== "lbs" ? { skinning } : {}),
          ...(handCollider !== "convex" ? { hand_collider: handCollider } : {}),
          ...(footCollider !== "convex" ? { foot_collider: footCollider } : {}),
          ...(handPose !== "open" ? { hand_pose: handPose } : {}),
          ...(msg.thumbPose !== undefined ? { thumb_pose: checkedThumbPose(msg.thumbPose) } : {}),
          ...(msg.armPose !== undefined ? { arm_pose: checkedArmPose(msg.armPose) } : {}) };
        if (!Number.isFinite(settings.arm_abduction_deg) || settings.arm_abduction_deg < 0 || settings.arm_abduction_deg > 180) {
          throw Error("Supply a finite drape arm angle from 0 to 180 degrees.");
        }
        if (typeof settings.two_start !== "boolean") throw Error("Second sewing-path comparison must be a boolean.");
        if (!["standing", "seated", "squat"].includes(settings.legs) ||
            !Number.isFinite(settings.leg_fraction) || settings.leg_fraction < 0 || settings.leg_fraction > 1) {
          throw Error("Choose standing, seated or squat legs and a finite leg fraction from 0 to 1.");
        }
        if (!Number.isSafeInteger(settings.max_settle_steps) || settings.max_settle_steps < 0 || settings.max_settle_steps > 256) {
          throw Error("Maximum extra settling steps must be a whole number from 0 to 256.");
        }
        if (msg.hipAbductionDeg !== undefined) {
          if (!Number.isFinite(msg.hipAbductionDeg) || Math.abs(msg.hipAbductionDeg) > 180)
            throw Error("Supply a hip angle per leg from −180 to 180 degrees.");
          if (msg.hipAbductionDeg !== 0) settings.hip_abduction_deg = msg.hipAbductionDeg;
        }
        if (msg.timeSubdivision !== undefined) {
          const value = msg.timeSubdivision;
          if (!value || typeof value !== "object" || Array.isArray(value) ||
              Object.keys(value).length !== 2 || Object.keys(value).some(key => !["max_halvings", "max_trials"].includes(key)) ||
              !Number.isSafeInteger(value.max_halvings) || value.max_halvings < 0 || value.max_halvings > 16 ||
              !Number.isSafeInteger(value.max_trials) || value.max_trials < 1 || value.max_trials > 65535) {
            throw Error("Time subdivision needs only max_halvings (whole 0–16) and max_trials (whole 1–65535).");
          }
          settings.time_subdivision = { max_halvings: value.max_halvings, max_trials: value.max_trials };
        }
        if (msg.newtonStrategy !== undefined) {
          const value = msg.newtonStrategy;
          if (!value || typeof value !== "object" || Array.isArray(value)) {
            throw Error("Newton strategy must be a valid tagged solver object.");
          }
          const keys = Object.keys(value);
          if (value.kind === "projected_newton" && keys.length === 1) {
            // Legacy default; omit from FoldSettings JSON.
          } else if (value.kind === "adaptive_ilu" && keys.length === 3 &&
              keys.every(key => ["kind", "pcg_iters", "max_shifts"].includes(key)) &&
              Number.isSafeInteger(value.pcg_iters) && value.pcg_iters >= 1 && value.pcg_iters <= 256 &&
              Number.isSafeInteger(value.max_shifts) && value.max_shifts >= 0 && value.max_shifts <= 16) {
            settings.newton_strategy = { kind: "adaptive_ilu", pcg_iters: value.pcg_iters, max_shifts: value.max_shifts };
          } else if (value.kind === "trust_region_steihaug" && keys.length === 5 &&
              keys.every(key => ["kind", "initial_radius", "max_radius", "min_radius", "cg_iters"].includes(key)) &&
              Number.isFinite(value.min_radius) && Number.isFinite(value.initial_radius) && Number.isFinite(value.max_radius) &&
              value.min_radius > 0 && value.initial_radius >= value.min_radius && value.max_radius >= value.initial_radius &&
              Number.isSafeInteger(value.cg_iters) && value.cg_iters >= 0 && value.cg_iters <= 4096) {
            settings.newton_strategy = { kind: "trust_region_steihaug", initial_radius: value.initial_radius,
              max_radius: value.max_radius, min_radius: value.min_radius, cg_iters: value.cg_iters };
          } else if (value.kind === "nedo" && keys.length === 6 &&
              keys.every(key => ["kind", "iterations", "polish", "truncation", "inertial_predictor", "monotone_guard"].includes(key)) &&
              Number.isSafeInteger(value.iterations) && value.iterations >= 1 && value.iterations <= 128 &&
              ["projected_newton", "trust_region", "fixed_iterations"].includes(value.polish) &&
              ["dat", "global_accd"].includes(value.truncation) &&
              typeof value.inertial_predictor === "boolean" && typeof value.monotone_guard === "boolean") {
            settings.newton_strategy = {
              kind: "nedo", iterations: value.iterations, polish: value.polish, truncation: value.truncation,
              inertial_predictor: value.inertial_predictor, monotone_guard: value.monotone_guard,
            };
          } else {
            throw Error("Newton strategy must be projected_newton, adaptive_ilu, trust_region_steihaug, or nedo with valid bounds.");
          }
        }
        if (msg.integrator !== undefined) {
          const value = msg.integrator;
          if (!value || typeof value !== "object" || Array.isArray(value)) {
            throw Error("Time integrator must be a valid tagged object.");
          }
          const keys = Object.keys(value);
          if (value.kind === "implicit_euler" && keys.length === 1) {
            // Legacy default; omit from FoldSettings JSON.
          } else if (value.kind === "generalized_alpha" && keys.length === 2 &&
              keys.every(key => ["kind", "rho_inf"].includes(key)) &&
              Number.isFinite(value.rho_inf) && value.rho_inf >= 0 && value.rho_inf <= 1) {
            settings.integrator = { kind: "generalized_alpha", rho_inf: value.rho_inf };
          } else {
            throw Error("Time integrator must be implicit_euler or generalized_alpha with finite rho_inf in [0, 1].");
          }
        }
        if (msg.schedule !== undefined) {
          const value = msg.schedule;
          const allowed = ["step_s", "sew_steps", "drape_steps", "newton_tol_m_s"];
          if (!value || typeof value !== "object" || Array.isArray(value) ||
              !Object.keys(value).length || Object.keys(value).some(key => !allowed.includes(key) || value[key] === undefined)) {
            throw Error("Custom integration schedule must specify only step_s, sew_steps, drape_steps, or newton_tol_m_s.");
          }
          if (value.step_s !== undefined) {
            if (typeof value.step_s !== "number" || !Number.isFinite(value.step_s) || value.step_s <= 0) {
              throw Error("Custom time step step_s must be finite and positive.");
            }
            settings.step_s = value.step_s;
          }
          if (value.sew_steps !== undefined) {
            if (!Number.isSafeInteger(value.sew_steps) || value.sew_steps < 0 || value.sew_steps > 512) {
              throw Error("Custom sewing step count must be a whole number from 0 to 512.");
            }
            settings.sew_steps = value.sew_steps;
          }
          if (value.drape_steps !== undefined) {
            if (!Number.isSafeInteger(value.drape_steps) || value.drape_steps < 0 || value.drape_steps > 512) {
              throw Error("Custom gravity step count must be a whole number from 0 to 512.");
            }
            settings.drape_steps = value.drape_steps;
          }
          if (value.newton_tol_m_s !== undefined) {
            if (typeof value.newton_tol_m_s !== "number" || !Number.isFinite(value.newton_tol_m_s) || value.newton_tol_m_s <= 0) {
              throw Error("Custom Newton tolerance newton_tol_m_s must be finite and positive.");
            }
            settings.newton_tol_m_s = value.newton_tol_m_s;
          }
          const effSew = settings.sew_steps ?? 12;
          const effDrape = settings.drape_steps ?? 36;
          if (effSew + effDrape < 6) {
            throw Error("Custom schedule needs at least 6 combined sewing and gravity steps.");
          }
          const longestSew = settings.two_start ? Math.max(effSew, 18) : effSew;
          if (longestSew + effDrape + settings.max_settle_steps > 512) {
            throw Error("Configured fold exceeds the 512-step browser work budget per sewing path (sew + drape + settle).");
          }
        }
        if (msg.elasticHoldSteps !== undefined) {
          const effDrape = settings.drape_steps ?? 36;
          if (!Number.isSafeInteger(msg.elasticHoldSteps) || msg.elasticHoldSteps < 0 || msg.elasticHoldSteps > effDrape) {
            throw Error(`Elastic hold window must be a whole number from 0 to the declared gravity steps (${effDrape}).`);
          }
          if (msg.elasticHoldSteps > 0) settings.elastic_hold_steps = msg.elasticHoldSteps;
        }
        if (msg.elasticEaN !== undefined) {
          if (typeof msg.elasticEaN !== "number" || !Number.isFinite(msg.elasticEaN) || msg.elasticEaN < 0) {
            throw Error("Elastic stiffness must be a finite number of newtons, zero or more (0 is no elastic).");
          }
          if (msg.elasticEaN !== 15) settings.elastic_ea_n = msg.elasticEaN;
        }
        if (msg.spacingMm !== undefined) {
          if (!Number.isFinite(msg.spacingMm) || msg.spacingMm < 12 || msg.spacingMm > 24) {
            throw Error("Browser base mesh spacing must be between 12 and 24 mm.");
          }
          if (msg.spacingMm !== 12) settings.spacing_mm = msg.spacingMm;
        }
        if (msg.staticEquilibrium !== undefined) {
          const value = msg.staticEquilibrium;
          if (!value || typeof value !== "object" || Array.isArray(value) ||
              Object.keys(value).length !== 2 ||
              Object.keys(value).some(key => !["correction_tolerance_m", "max_newton_iterations"].includes(key)) ||
              typeof value.correction_tolerance_m !== "number" || !Number.isFinite(value.correction_tolerance_m) ||
              value.correction_tolerance_m <= 0 || !Number.isFinite(value.correction_tolerance_m * 1e3) ||
              !Number.isSafeInteger(value.max_newton_iterations) || value.max_newton_iterations < 1 || value.max_newton_iterations > 1000) {
            throw Error("Static equilibrium needs finite positive correction_tolerance_m and max_newton_iterations (whole 1–1000).");
          }
          settings.static_equilibrium = {
            correction_tolerance_m: value.correction_tolerance_m,
            max_newton_iterations: value.max_newton_iterations,
          };
        }
        if (msg.bendingModel !== undefined) {
          if (msg.bendingModel === "quadratic") {
            // Legacy default; omit from FoldSettings JSON.
          } else if (msg.bendingModel === "discrete_shells") {
            settings.bending_model = "discrete_shells";
          } else {
            throw Error("Bending model must be quadratic or discrete_shells.");
          }
        }
        if (msg.compressionModel !== undefined) {
          if (msg.compressionModel === "axis_aligned") {
            // Legacy default; omit from FoldSettings JSON.
          } else if (msg.compressionModel === "principal") {
            settings.compression_model = "principal";
          } else {
            throw Error("Compression model must be axis_aligned or principal.");
          }
        }
        if (msg.damping !== undefined) {
          const value = msg.damping;
          const allowed = ["air_drag", "rayleigh_membrane_s", "rayleigh_bending_s"];
          if (!value || typeof value !== "object" || Array.isArray(value) ||
              Object.keys(value).some(key => !allowed.includes(key))) {
            throw Error("Damping options must contain only air_drag, rayleigh_membrane_s, or rayleigh_bending_s.");
          }
          const out = {};
          if (value.air_drag !== undefined) {
            const d = value.air_drag;
            const dReq = ["rho_air_kg_m3", "c_normal", "c_tangent", "eps_v_m_s"];
            const dKeys = [...dReq, "air_velocity_m_s"];
            if (!d || typeof d !== "object" || Array.isArray(d) ||
                Object.keys(d).some(k => !dKeys.includes(k)) ||
                dReq.some(k => !Object.hasOwn(d, k)) ||
                typeof d.rho_air_kg_m3 !== "number" || !Number.isFinite(d.rho_air_kg_m3) || d.rho_air_kg_m3 < 0 ||
                typeof d.c_normal !== "number" || !Number.isFinite(d.c_normal) || d.c_normal < 0 ||
                typeof d.c_tangent !== "number" || !Number.isFinite(d.c_tangent) || d.c_tangent < 0 ||
                typeof d.eps_v_m_s !== "number" || !Number.isFinite(d.eps_v_m_s) || d.eps_v_m_s <= 0) {
              throw Error("Air drag requires finite nonnegative rho_air_kg_m3, c_normal, c_tangent and positive eps_v_m_s.");
            }
            const dragOut = { rho_air_kg_m3: d.rho_air_kg_m3, c_normal: d.c_normal, c_tangent: d.c_tangent, eps_v_m_s: d.eps_v_m_s };
            if (Object.hasOwn(d, "air_velocity_m_s")) {
              const w = d.air_velocity_m_s;
              if (!Array.isArray(w) || w.length !== 3 || w.some(c => typeof c !== "number" || !Number.isFinite(c))) {
                throw Error("Air drag air_velocity_m_s must be a 3-element array of finite numbers in m/s.");
              }
              const w2 = w[0] * w[0] + w[1] * w[1] + w[2] * w[2];
              const w3 = w2 * Math.sqrt(w2);
              if (!Number.isFinite(w2) || !Number.isFinite(w3) || !Number.isFinite(d.rho_air_kg_m3 * (d.c_normal + d.c_tangent) * w3)) {
                throw Error("Air drag air_velocity_m_s overflows aerodynamic drag arithmetic.");
              }
              if (w[0] !== 0 || w[1] !== 0 || w[2] !== 0) {
                dragOut.air_velocity_m_s = [w[0] === 0 ? 0 : w[0], w[1] === 0 ? 0 : w[1], w[2] === 0 ? 0 : w[2]];
              }
            }
            out.air_drag = dragOut;
          }
          for (const key of ["rayleigh_membrane_s", "rayleigh_bending_s"]) {
            if (value[key] !== undefined) {
              if (typeof value[key] !== "number" || !Number.isFinite(value[key]) || value[key] < 0) {
                throw Error(`${key} must be a finite nonnegative duration in seconds.`);
              }
              if (value[key] > 0) out[key] = value[key];
            }
          }
          if (Object.keys(out).length > 0) settings.damping = out;
        }
        if (msg.adaptiveBarrier !== undefined) {
          const b = msg.adaptiveBarrier;
          const bKeys = ["target_gap_fraction", "min_gap_fraction", "growth_factor", "membrane_floor_scale", "kappa_min", "kappa_max"];
          if (!b || typeof b !== "object" || Array.isArray(b) ||
              Object.keys(b).length !== 6 || Object.keys(b).some(k => !bKeys.includes(k)) ||
              bKeys.some(k => typeof b[k] !== "number" || !Number.isFinite(b[k])) ||
              !(b.target_gap_fraction > 0 && b.target_gap_fraction < 1) ||
              !(b.min_gap_fraction > 0 && b.min_gap_fraction <= b.target_gap_fraction) ||
              !(b.growth_factor >= 1 && b.growth_factor <= 16) ||
              !(b.membrane_floor_scale >= 0 && b.membrane_floor_scale <= 1) ||
              b.kappa_min <= 0 || b.kappa_max < b.kappa_min) {
            throw Error("Adaptive barrier policy parameters are out of range.");
          }
          settings.adaptive_barrier = {
            target_gap_fraction: b.target_gap_fraction, min_gap_fraction: b.min_gap_fraction,
            growth_factor: b.growth_factor, membrane_floor_scale: b.membrane_floor_scale,
            kappa_min: b.kappa_min, kappa_max: b.kappa_max,
          };
        }
        for (const [msgKey, wireKey] of [["stickSlip", "stick_slip"], ["selfStickSlip", "self_stick_slip"]]) {
          if (msg[msgKey] !== undefined) {
            const s = msg[msgKey];
            const sKeys = ["mu_s", "mu_k", "transition_v_m_s"];
            if (!s || typeof s !== "object" || Array.isArray(s) ||
                Object.keys(s).length !== 3 || Object.keys(s).some(k => !sKeys.includes(k)) ||
                sKeys.some(k => typeof s[k] !== "number" || !Number.isFinite(s[k])) ||
                s.mu_k < 0 || s.mu_s < s.mu_k || s.transition_v_m_s <= 0) {
              throw Error("Stick-slip friction requires 0 <= mu_k <= mu_s and positive transition_v_m_s.");
            }
            if (wireKey === "self_stick_slip" && !(settings.self_contact_mm > 0)) {
              throw Error("Cloth-cloth self stick-slip friction requires self-contact to be enabled.");
            }
            settings[wireKey] = { mu_s: s.mu_s, mu_k: s.mu_k, transition_v_m_s: s.transition_v_m_s };
          }
        }
        if (msg.mesh !== undefined) {
          const m = msg.mesh;
          const mKeys = ["min_spacing_mm", "cvt_iterations", "max_turning_angle_rad", "gather_refinement"];
          if (!m || typeof m !== "object" || Array.isArray(m) ||
              Object.keys(m).some(k => !mKeys.includes(k))) {
            throw Error("Mesh options contain an unknown field.");
          }
          const out = {};
          if (m.min_spacing_mm !== undefined) {
            if (typeof m.min_spacing_mm !== "number" || !Number.isFinite(m.min_spacing_mm) || m.min_spacing_mm <= 0 || m.min_spacing_mm > 12 || 12 / m.min_spacing_mm > 8) {
              throw Error("Adaptive mesh min_spacing_mm must be in [1.5, 12] mm.");
            }
            out.min_spacing_mm = m.min_spacing_mm;
          }
          if (m.cvt_iterations !== undefined) {
            if (!Number.isSafeInteger(m.cvt_iterations) || m.cvt_iterations < 0 || m.cvt_iterations > 32) {
              throw Error("Mesh cvt_iterations must be a whole number in 0–32.");
            }
            if (m.cvt_iterations > 0) out.cvt_iterations = m.cvt_iterations;
          }
          if (m.max_turning_angle_rad !== undefined) {
            if (typeof m.max_turning_angle_rad !== "number" || !Number.isFinite(m.max_turning_angle_rad) || m.max_turning_angle_rad < 0.05 || m.max_turning_angle_rad > Math.PI) {
              throw Error("Mesh max_turning_angle_rad must be in [0.05, π].");
            }
            if (out.min_spacing_mm === undefined && m.max_turning_angle_rad !== 0.12) {
              throw Error("Mesh max_turning_angle_rad requires min_spacing_mm.");
            }
            if (m.max_turning_angle_rad !== 0.12) out.max_turning_angle_rad = m.max_turning_angle_rad;
          }
          if (m.gather_refinement !== undefined) {
            if (typeof m.gather_refinement !== "number" || !Number.isFinite(m.gather_refinement) || m.gather_refinement < 1 || m.gather_refinement > 8) {
              throw Error("Mesh gather_refinement must be in [1, 8].");
            }
            if (out.min_spacing_mm === undefined && m.gather_refinement !== 2) {
              throw Error("Mesh gather_refinement requires min_spacing_mm.");
            }
            if (m.gather_refinement !== 2) out.gather_refinement = m.gather_refinement;
          }
          if (Object.keys(out).length > 0) settings.mesh = out;
        }
        if (msg.construction !== undefined) {
          const c = msg.construction;
          const cKeys = ["hem_width_mm", "hem_mass_multiplier", "hem_bending_multiplier", "seam_width_mm", "seam_mass_multiplier", "seam_bending_multiplier"];
          if (!c || typeof c !== "object" || Array.isArray(c) ||
              Object.keys(c).length !== 6 || Object.keys(c).some(k => !cKeys.includes(k)) ||
              cKeys.some(k => typeof c[k] !== "number" || !Number.isFinite(c[k])) ||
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
            settings.construction = {
              hem_width_mm: c.hem_width_mm, hem_mass_multiplier: c.hem_mass_multiplier, hem_bending_multiplier: c.hem_bending_multiplier,
              seam_width_mm: c.seam_width_mm, seam_mass_multiplier: c.seam_mass_multiplier, seam_bending_multiplier: c.seam_bending_multiplier,
            };
          }
        }
        if (msg.startSelfRepulsion !== undefined) {
          const r = msg.startSelfRepulsion;
          const rKeys = ["min_separation_m", "stiffness", "period", "max_candidate_checks"];
          if (!r || typeof r !== "object" || Array.isArray(r) ||
              Object.keys(r).some(k => !rKeys.includes(k)) ||
              typeof r.min_separation_m !== "number" || !Number.isFinite(r.min_separation_m) || r.min_separation_m <= 0 || r.min_separation_m > 0.1 ||
              typeof r.stiffness !== "number" || !Number.isFinite(r.stiffness) || r.stiffness <= 0 || r.stiffness > 1 ||
              !Number.isSafeInteger(r.period) || r.period < 1 || r.period > 25) {
            throw Error("Start self-repulsion requires min_separation_m in (0, 0.1] m, stiffness in (0, 1], and period in 1–25.");
          }
          const out = { min_separation_m: r.min_separation_m, stiffness: r.stiffness, period: r.period };
          if (Object.hasOwn(r, "max_candidate_checks")) {
            if (!Number.isSafeInteger(r.max_candidate_checks) || r.max_candidate_checks < 1 || r.max_candidate_checks > 128000000) {
              throw Error("Start self-repulsion max_candidate_checks must be an integer in 1–128000000.");
            }
            if (r.max_candidate_checks !== 32000000) out.max_candidate_checks = r.max_candidate_checks;
          }
          settings.start_self_repulsion = out;
        }
        const configured = (!imported && settings.arm_abduction_deg !== 35) ||
          settings.legs !== "standing" || settings.leg_fraction !== 1 || settings.hip_abduction_deg !== undefined || skinning !== "lbs" ||
          handCollider !== "convex" || footCollider !== "convex" || handPose !== "open" || settings.thumb_pose !== undefined || settings.arm_pose !== undefined ||
          settings.max_settle_steps !== 0 || settings.elastic_hold_steps !== undefined || settings.elastic_ea_n !== undefined ||
          settings.spacing_mm !== undefined || settings.time_subdivision !== undefined ||
          settings.newton_strategy !== undefined || settings.integrator !== undefined ||
          settings.step_s !== undefined || settings.sew_steps !== undefined ||
          settings.drape_steps !== undefined || settings.newton_tol_m_s !== undefined ||
          settings.static_equilibrium !== undefined ||
          settings.bending_model !== undefined || settings.compression_model !== undefined ||
          settings.damping !== undefined || settings.adaptive_barrier !== undefined ||
          settings.stick_slip !== undefined || settings.self_stick_slip !== undefined ||
          settings.mesh !== undefined || settings.construction !== undefined ||
          settings.start_self_repulsion !== undefined;
        const useNedo = settings.newton_strategy?.kind === "nedo";
        if (useNedo) {
          if (msg.nedoWeights == null) {
            throw Error("Load a local .ftxnedo or .nedo NeDO weights file before draping with NeDO.");
          }
          if (typeof ftx.fold_up_with_nedo !== "function") {
            throw Error("Rebuild web/pkg via ./tools/build_web.sh: missing fold_up_with_nedo.");
          }
        } else if (msg.nedoWeights != null) {
          throw Error("NeDO weights require Newton strategy nedo.");
        }
        if (!useNedo && configured && typeof ftx.fold_up_configured !== "function") {
          throw Error("Rebuild web/pkg: missing configured pose and settling drape engine.");
        }
        if (!useNedo && !configured && imported && typeof ftx.fold_up_with_body_fit !== "function") {
          throw Error("Rebuild web/pkg: missing accepted-body drape engine.");
        }
        const model = new ftx.WebBody(new Uint8Array(msg.bytes));
        try {
          const fold = useNedo
            ? ftx.fold_up_with_nedo(model, msg.pattern, msg.measurements, msg.fit, JSON.stringify(settings), imported ? msg.bodyFit : undefined, checkedNedoBytes(msg.nedoWeights))
            : configured
            ? ftx.fold_up_configured(model, msg.pattern, msg.measurements, msg.fit, JSON.stringify(settings), imported ? msg.bodyFit : undefined)
            : imported
            ? ftx.fold_up_with_body_fit(model, msg.pattern, msg.measurements, msg.fit, msg.selfContactMm, settings.two_start, msg.bodyFit, msg.armDeg)
            : ftx.fold_up(model, msg.pattern, msg.measurements, msg.fit, msg.selfContactMm, settings.two_start);
          try { reportText = fold.report(); result = json(reportText); viewer = fold.viewer(); }
          finally { fold.free(); }
        } finally { model.free(); }
        files = [file("sim_report.json", reportText), file("fold_viewer.html", viewer, "text/html")];
        files.push(file("fold-settings.json", JSON.stringify(settings)));
        if (msg.measurementSources !== undefined) files.push(file("measurements.json", msg.measurements));
        if (imported) files.push(file("body_fit.json", msg.bodyFit));
        break;
      }
      case "vaporSurface": {
        if (typeof ftx.thermal_vapor_surface !== "function") throw Error("Rebuild web/pkg: missing draped vapor engine.");
        raw = ftx.thermal_vapor_surface(msg.report, msg.conditions); result = json(raw);
        if (typeof result.replay_request_json !== "string") throw Error("Rebuild web/pkg: missing frozen vapor-surface replay.");
        files = [file("vapor-surface-report.json", raw), file("vapor-surface-replay.json", result.replay_request_json),
          file("vapor-surface-conditions.json", msg.conditions), file("vapor-source-drape.json", msg.report)];
        break;
      }
      case "heat":
        raw = ftx.thermal_steady_surface(msg.report, msg.conditions); result = json(raw);
        files = [file("thermal-surface.json", raw), file("heat-source-drape.json", msg.report),
          file("heat-surface-conditions.json", msg.conditions)]; break;
      case "coverage": {
        // Validate each complete JSON fragment, but preserve its number representation. A JS
        // parse/stringify round trip would invalidate the Rust material/geometry receipt hashes.
        for (const fragment of [msg.report, msg.map, msg.conditions]) json(fragment);
        let bridges = "";
        if (msg.thermalBridges !== undefined) {
          json(msg.thermalBridges);
          bridges = `,"thermal_bridges":${msg.thermalBridges}`;
        }
        raw = ftx.thermal_steady_coverage(`{"schema":"ftx-steady-coverage-request/1","report":${msg.report},"map":${msg.map},"conditions":${msg.conditions}${bridges}}`);
        result = json(raw);
        files = [file("thermal-coverage.json", raw), file("coverage-source-drape.json", msg.report),
          file("coverage-map.json", msg.map), file("coverage-conditions.json", msg.conditions)];
        if (msg.thermalBridges !== undefined) files.push(file("coverage-bridges.json", msg.thermalBridges));
        break;
      }
      case "cut": {
        const index = msg.rollIndex ?? 0;
        if (ftx.roll_job !== undefined) {
          if (!Number.isSafeInteger(index) || index < 0 || index > 0xffffffff) throw Error("Preview marker number must be a positive integer within the supported range.");
          if (typeof ftx.roll_job !== "function") throw Error("Rebuild web/pkg: invalid single-run roll engine.");
          const job = json(ftx.roll_job(msg.pattern, msg.options, index));
          if (job.schema !== "ftx-roll-job/1" || typeof job.plan_json !== "string" || job.roll_index !== index) {
            throw Error("Rebuild web/pkg: incomplete roll job response.");
          }
          raw = job.plan_json; result = json(raw);
          if (!result.rolls?.[index]) throw Error("Roll preview does not identify an allocated marker.");
          files = [file("cut-plan.json", raw)];
          if (typeof job.preview_svg === "string" && job.preview_refusal == null) {
            picture = job.preview_svg; files.push(file(`roll-${index}.svg`, picture, "image/svg+xml"));
          } else if (job.preview_svg == null && job.preview_refusal?.message) {
            files.push(file("roll-preview-refusal.json", job.preview_refusal));
          } else throw Error("Roll preview needs either its SVG or its explicit refusal.");
          break;
        }
        raw = ftx.cut_plan(msg.pattern, msg.options); result = json(raw);
        files = [file("cut-plan.json", raw)];
        // Older bundles retain their existing two-export path and marker diagnostics.
        if (result.rolls.length) {
          if (!Number.isSafeInteger(index) || index < 0 || index >= result.rolls.length) {
            throw Error(`Preview marker number must be between 1 and ${result.rolls.length}.`);
          }
          picture = ftx.cut_svg(msg.pattern, msg.options, index);
          files.push(file(`roll-${index}.svg`, picture, "image/svg+xml"));
        }
        break;
      }
      case "stockIdentities":
      case "stockPrice": {
        const pricing = msg.type === "stockPrice", api = pricing ? ftx.stock_price : ftx.stock_identities;
        if (typeof api !== "function") throw Error("Rebuild web/pkg: missing exact finite-stock purchasing.");
        raw = pricing ? api(msg.pattern, msg.stockRequest, msg.stockPricing) : api(msg.pattern, msg.stockRequest);
        result = json(raw);
        const prefix = pricing ? "stock-price" : "stock-identities";
        files = [file(`${prefix}.json`, raw), file(`${prefix}-pattern.json`, msg.pattern),
          file(`${prefix}-stock-request.json`, msg.stockRequest)];
        if (pricing) files.push(file("stock-price-pricing.json", msg.stockPricing));
        break;
      }
      case "cutJob": {
        if (typeof ftx.material_cut_job !== "function") throw Error("Rebuild web/pkg: missing complete mixed cutting jobs.");
        raw = ftx.material_cut_job(msg.pattern, msg.cutJobRequest); result = json(raw);
        if (result.complete_inventory !== true || typeof result.pattern_json !== "string" ||
            typeof result.replay_request_json !== "string") throw Error("Rebuild web/pkg: incomplete mixed cutting job response.");
        files = [file("cut-job.json", raw), file("original-pattern.json", msg.pattern),
          file("original-cut-job-request.json", msg.cutJobRequest),
          file("cut-job-pattern.json", result.pattern_json), file("cut-job-request.json", result.replay_request_json)];
        break;
      }
      case "stock": {
        // Older bundles keep their existing single-product contract. Unknown optimizer options
        // still fail their native request parser; the worker never removes or rewrites a policy.
        if (ftx.stock_job === undefined) {
          raw = ftx.stock_plan(msg.pattern, msg.stockRequest); result = json(raw);
          const residual = ftx.stock_residual(msg.pattern, msg.stockRequest); json(residual);
          files = [file("finite-stock-plan.json", raw), file("residual-stock-request.json", residual)];
          const i = result.markers.findIndex(m => m.placements.length);
          if (i >= 0) {
            picture = ftx.stock_svg(msg.pattern, msg.stockRequest, i);
            files.push(file(`stock-${i}.svg`, picture, "image/svg+xml"));
          }
          files.push(file("original-stock-pattern.json", msg.pattern), file("original-stock-request.json", msg.stockRequest));
          break;
        }
        if (typeof ftx.stock_job !== "function") throw Error("Rebuild web/pkg: invalid single-run finite-stock engine.");
        const job = json(ftx.stock_job(msg.pattern, msg.stockRequest));
        if (job.schema !== "ftx-stock-job/1" || typeof job.plan_json !== "string" || typeof job.residual_json !== "string") {
          throw Error("Rebuild web/pkg: incomplete finite-stock job response.");
        }
        raw = job.plan_json; result = json(raw); json(job.residual_json);
        const i = job.stock_index;
        if (!Number.isInteger(i) || i < 0 || !result.markers?.[i]?.placements?.length) {
          throw Error("Finite-stock preview does not identify an allocated item.");
        }
        files = [file("finite-stock-plan.json", raw), file("residual-stock-request.json", job.residual_json)];
        if (typeof job.preview_svg === "string" && job.preview_refusal == null) {
          picture = job.preview_svg; files.push(file(`stock-${i}.svg`, picture, "image/svg+xml"));
        } else if (job.preview_svg == null && job.preview_refusal?.message) {
          files.push(file("stock-preview-refusal.json", job.preview_refusal));
        } else {
          throw Error("Finite-stock preview needs either its SVG or its explicit refusal.");
        }
        if (result.optimization) files.push(file("stock-optimization.json", result.optimization));
        if (result.purchasing != null) {
          if (typeof job.purchasing_json !== "string") throw Error("Rebuild web/pkg: missing source-preserving stock purchasing receipt.");
          json(job.purchasing_json);
          files.push(file("stock-purchasing.json", job.purchasing_json));
        } else if (job.purchasing_json != null) {
          throw Error("Unexpected purchasing receipt without a priced stock plan.");
        }
        files.push(file("original-stock-pattern.json", msg.pattern), file("original-stock-request.json", msg.stockRequest));
        break;
      }
      case "price":
        raw = ftx.cut_price(msg.pattern, msg.options, msg.quotes, msg.market); result = json(raw);
        files = [file("cut-price.json", raw)]; break;
      case "sew": {
        if (msg.selectRecipes !== undefined && typeof msg.selectRecipes !== "boolean") throw Error("Declare sewing recipe selection as a boolean.");
        if (msg.planOnly !== undefined && typeof msg.planOnly !== "boolean") throw Error("Declare plan-only sewing as a boolean.");
        let options = msg.options;
        if (msg.selectRecipes) {
          if (typeof ftx.sew_select !== "function") throw Error("Rebuild web/pkg: missing sewing recipe selection.");
          raw = ftx.sew_select(msg.pattern, msg.options);
          const selection = json(raw);
          if (!selection.report || !Array.isArray(selection.report.trials) ||
              !(selection.selected_options_json === null || typeof selection.selected_options_json === "string")) {
            throw Error("Rebuild web/pkg: incomplete sewing selection result.");
          }
          result = { selection, program: null };
          files = [file("sewing-selection.json", raw), file("sewing-selection-request.json", msg.options),
            file("original-pattern.json", msg.pattern)];
          options = selection.selected_options_json;
          if (options === null) break;
          files.push(file("selected-sewing-options.json", options));
        }
        let expansionRefusal;
        if (!msg.planOnly) {
          try {
            raw = ftx.sew_stitches(msg.pattern, options);
          } catch (error) {
            // Only the per-copy expansion limit is independent of plan admission.
            // Never turn a geometry, source, machine or engine failure into success.
            if (error.message !== "expanded sewing program exceeds stitch budget") throw error;
            expansionRefusal = error.message;
          }
        }
        if (msg.planOnly || expansionRefusal) {
          if (typeof ftx.sew_plan !== "function") throw Error("Rebuild web/pkg: missing sewing planner.");
          raw = ftx.sew_plan(msg.pattern, options);
          const plan = json(raw);
          if (!plan.schema?.startsWith("ftx-sewing-plan/") || !Array.isArray(plan.seams) ||
              plan.hardware_execution_authorized !== false || plan.physical_seam_quality_validated !== false) {
            throw Error("Rebuild web/pkg: incomplete sewing plan.");
          }
          result = { ...result, plan, expansionRefusal };
          files.push(file("sewing-plan.json", raw));
          if (!msg.selectRecipes) files.push(file("original-pattern.json", msg.pattern), file("sewing-options.json", options));
        } else {
          if (msg.selectRecipes) result.program = json(raw);
          else result = json(raw);
          files.push(file("sewing-program.json", raw));
        }
        break;
      }
      case "sewPreview": {
        if (typeof msg.pattern !== "string" || typeof msg.options !== "string") {
          throw Error("Sewing preview requires the exact retained pattern and options JSON text.");
        }
        const identity = value => typeof value === "string" && value.trim().length > 0 && value.length <= 512;
        if (!identity(msg.operation) || (msg.cell !== undefined && !identity(msg.cell))) {
          throw Error("Choose a retained sewing operation and, when required, an explicit machine cell.");
        }
        // The native renderer rebuilds the complete qualified job and chooses the actual cell's
        // source geometry. A preview refusal does not replace the separately retained stitch plan.
        if (msg.cell === undefined) {
          if (typeof ftx.sew_svg !== "function") throw Error("Rebuild web/pkg: missing canonical sewing previews.");
          picture = ftx.sew_svg(msg.pattern, msg.options, msg.operation);
        } else {
          if (typeof ftx.sew_cell_svg !== "function") throw Error("Rebuild web/pkg: missing canonical sewing cell previews.");
          picture = ftx.sew_cell_svg(msg.pattern, msg.options, msg.cell, msg.operation);
        }
        if (typeof picture !== "string" || !picture.trim()) throw Error("The sewing engine returned no preview SVG.");
        const selected = { operation: msg.operation, cell: msg.cell ?? null };
        result = { ...selected, hardware_execution_authorized: false };
        files = [file("sewing-preview.svg", picture, "image/svg+xml"),
          file("sewing-options.json", msg.options), file("original-pattern.json", msg.pattern),
          file("sewing-preview-selection.json", selected)];
        break;
      }
      case "exports": {
        for (const fragment of [msg.pattern, msg.fit, msg.measurements]) json(fragment);
        const round = ftx.run(`{"pattern":${msg.pattern},"fit_spec":${msg.fit},"body":{"mode":"file","measurements":${msg.measurements}}}`, msg.today, msg.created);
        try {
          result = json(round.page());
          if (result.errors || result.status === "BLOCKED") throw Error(JSON.stringify(result.errors || result));
          files = [{ name: round.zip_name(), bytes: round.zip(), mime: "application/zip" }];
        } finally { round.free(); }
        break;
      }
      case "microclimate": {
        if (typeof ftx.thermal_microclimate !== "function") throw Error("Rebuild web/pkg: missing microclimate thermal engine.");
        if (typeof msg.microclimateRequest !== "string" || new TextEncoder().encode(msg.microclimateRequest).byteLength > 16 * 1024 * 1024) {
          throw Error("Microclimate request must be JSON text of at most 16 MiB.");
        }
        raw = ftx.thermal_microclimate(msg.microclimateRequest); result = json(raw);
        files = [file("microclimate-report.json", raw), file("microclimate-request.json", msg.microclimateRequest)];
        break;
      }
      case "lowerVisco": {
        if (typeof ftx.material_lower_visco !== "function") throw Error("Rebuild web/pkg: missing fractional viscoelastic lowering engine.");
        if (typeof msg.viscoRequest !== "string" || new TextEncoder().encode(msg.viscoRequest).byteLength > 16 * 1024 * 1024) {
          throw Error("Viscoelastic lowering request must be JSON text of at most 16 MiB.");
        }
        raw = ftx.material_lower_visco(msg.viscoRequest); result = json(raw);
        files = [file("viscoelastic-lowering-report.json", raw), file("viscoelastic-lowering-request.json", msg.viscoRequest)];
        break;
      }
      default: throw Error("Unknown material workbench operation.");
    }
    if (msg.type === "stock") {
      try { files.push(file("stock-review.html", stockReview(result), "text/html")); }
      catch (e) { files.push(file("stock-review-refusal.json", { message: String(e.message || e) })); }
    }
    if (msg.outfit) {
      files.push(file("outfit-request.json", msg.outfit.request_json),
        file("outfit-composition.json", msg.outfit.composition_json),
        file("outfit-pattern.json", msg.type === "bind" ? result.pattern_json : msg.pattern));
    }
    // Retain the exact evidence consumed above, after any supplemental measurement fusion.
    const evaluatedInputs = ["exports", "fold"].includes(msg.type) ?
      { pattern: msg.pattern, fit: msg.fit, measurements: msg.measurements } : null;
    postMessage({ type: "result", request: msg.request, op: msg.type, result, files, viewer, picture, reportText,
      ...(refinements ? { refinements } : {}),
      ...(inspectedLayers ? { inspectedLayers } : {}),
      ...(evaluatedInputs ? { evaluatedInputs } : {}) },
      files.filter(f => f.bytes).map(f => f.bytes.buffer));
  } catch (e) {
    const fatal = e instanceof WebAssembly.RuntimeError;
    if (fatal) failure = e;
    postMessage({ type: "error", request: msg.request, op: msg.type, fatal, message: String(e.message || e) });
  } finally { active = null; }
};
