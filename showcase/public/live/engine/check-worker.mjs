// "Check this pose": the live figure's cloth state handed to the production solver (ftx-wasm, the same engine the
// posing room and the workbenches run) in a worker. The worker resumes the garment's session exactly as the bake
// recorded it (the garment header's `source.session`, written by scripts/bake-live-garment.mjs: form, pattern,
// settings, pose, and the checkpointed state), then WebDrapeSession.certify moves the session's collision surface to
// the posed form and the cloth to the live positions, refuses a state that crosses the form, and otherwise settles it
// with projected Newton, the body still.
//
//   page -> worker  { type: "warmup", header: "<garment header URL>" }
//                   { type: "refine", id, header, collision: Float32Array, cloth: Float32Array, settings? }
//                   { type: "certify", id, header: "<garment header URL>", collision: Float32Array, cloth: Float32Array,
//                     settings? }
//   worker -> page  { type: "warmed", header }
//                 | { type: "progress", id, line }
//                 | { type: "certified", id, report, seconds }
//                 | { type: "refined", id, report, seconds }
//                 | { type: "refine_error", id, message }
//                 | { type: "error", id, message }
// Every reply carries its request's id: a page that has moved on to another pose ignores the replies of an older one.
// certify works on a copy, so one resumed session serves every check and background refinement of that garment.

const PKG = "/live/engine/wasm/";
let wasm = null;
const sessions = new Map();  // garment header URL -> Promise of its resumed session (dropped again if it fails)

async function fetched(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`could not load ${url}`);
  return r;
}

async function bytes(url, gzipped) {
  const r = await fetched(url);
  const stream = gzipped ? r.body.pipeThrough(new DecompressionStream("gzip")) : r.body;
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

function engine(progress) {
  wasm ??= (async () => {
    progress("loading the production solver");
    const module = await import(PKG + "ftx_wasm.js");
    globalThis.ftxProgress = () => {};
    let code;
    try { code = await bytes(PKG + "ftx_wasm_bg.wasm.gz", true); } catch { code = await bytes(PKG + "ftx_wasm_bg.wasm", false); }
    await module.default({ module_or_path: code });
    return module;
  })().catch(error => { wasm = null; throw error; });
  return wasm;
}

async function sha256(data) {
  const d = await crypto.subtle.digest("SHA-256", data);
  return Array.from(new Uint8Array(d), b => b.toString(16).padStart(2, "0")).join("");
}

// Match live-engine.mjs `upgradeLegacyClothModel`: legacy baked sessions (`bolero`, `dolman`, `trousers`) omitted
// `compression_model` / `bending_model`, defaulting to unsoftened axis-aligned rubber compression and quadratic bending.
// Upgrade them to principal compression softening + Discrete Shells dihedral bending while keeping `self_contact_mm`
// identical to the checkpoint so resume never fails on a pre-existing checkpoint clearance.
function upgradedSessionSettings(header, base) {
  const s = { ...(base ?? {}) };
  const allUnsoftened = Array.isArray(header.materials)
    && header.materials.every(m => (m.compression?.[0] ?? 1) >= 0.99 && (m.compression?.[1] ?? 1) >= 0.99);
  if (!s.compression_model && (header.compression_model ?? "axis_aligned") === "axis_aligned" && allUnsoftened) {
    const b = header.bending ?? 1e-5;
    s.compression_model = "principal";
    s.compression = b >= 2e-4 ? 0.16 : b >= 7e-5 ? 0.06 : b < 2e-5 ? 0.04 : 0.05;
  }
  if (!s.bending_model && (header.bending_model ?? "quadratic") !== "discrete_shells") {
    s.bending_model = "discrete_shells";
  }
  return s;
}

function session(headerUrl, progress) {
  if (!sessions.has(headerUrl)) {
    sessions.set(headerUrl, (async () => {
      const w = await engine(progress);
      progress("putting the sewn garment back on the form");
      const header = await (await fetched(headerUrl)).json();
      const s = header.source?.session;
      if (!s) throw new Error("this garment has no recorded session to check against");
      const at = url => new URL(url, new URL(headerUrl, location.href)).href;
      const [formHeader, formBin, pattern, state] = await Promise.all([
        fetched(at(s.form_header)).then(r => r.text()),
        bytes(at(s.form_data), true),
        fetched(at(s.pattern)).then(r => r.text()),
        bytes(at(s.state), true),
      ]);
      if (state.byteLength !== 8 * s.state_count || (s.state_sha256 && await sha256(state) !== s.state_sha256)) {
        throw new Error("the recorded session state does not match its header");
      }
      const settings = upgradedSessionSettings(header, s.settings);
      return w.WebDrapeSession.resume(formHeader, formBin, pattern, JSON.stringify(settings), s.left, s.right,
        new Float64Array(state.buffer, state.byteOffset, s.state_count));
    })().catch(error => { sessions.delete(headerUrl); throw error; }));
  }
  return sessions.get(headerUrl);
}

onmessage = async ({ data: message }) => {
  if (!message) return;
  if (message.type === "warmup") {
    try {
      await session(message.header, () => {});
      postMessage({ type: "warmed", header: message.header });
    } catch {
      // Warmup is opportunistic; an explicit refine or check will surface any error.
    }
    return;
  }
  if (message.type !== "certify" && message.type !== "refine") return;
  const id = message.id;
  const isRefine = message.type === "refine";
  const progress = isRefine ? () => {} : line => postMessage({ type: "progress", id, line });
  try {
    const s = await session(message.header, progress);
    progress("the production solver is settling the pose");
    const t0 = performance.now();
    const report = JSON.parse(s.certify(message.collision, message.cloth, JSON.stringify(message.settings ?? {})));
    postMessage({ type: isRefine ? "refined" : "certified", id, report, seconds: (performance.now() - t0) / 1000 });
  } catch (error) {
    postMessage({ type: isRefine ? "refine_error" : "error", id, message: String(error?.message ?? error) });
  }
};
