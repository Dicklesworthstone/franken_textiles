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

import { upgradedSessionSettings } from "./cloth-mesh.mjs";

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
      const solver = w.WebDrapeSession.resume(formHeader, formBin, pattern, JSON.stringify(settings), s.left, s.right,
        new Float64Array(state.buffer, state.byteOffset, s.state_count));
      // Same vertex count doesn't imply the same welds or indexing. Compare
      // the resumed solver's ordered faces to the ones actually on the GPU.
      const { offset, count } = JSON.parse(solver.live_export_header()).arrays.tri_v;
      const data = solver.live_export_data();
      const tris = new Uint32Array(data.buffer, data.byteOffset + offset, count);
      return { solver, tris, stateHash: s.state_sha256 };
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
    const { solver, tris, stateHash } = await session(message.header, progress);
    if ((message.stateHash && stateHash !== message.stateHash) ||
        (message.tris && (message.tris.length !== tris.length || tris.some((v, i) => v !== message.tris[i])))) {
      throw new Error("The solver and preview have different garment data. Reload before checking this pose.");
    }
    progress("the production solver is settling the pose");
    const t0 = performance.now();
    // Old bolero checkpoints had no self-contact. Resume them unchanged, then request
    // the live engine's 1 mm fallback on the posed copy. Thicker bakes retain their own gap.
    // The lifted cotton sleeve still moved at 1.74 mm/s after 48 steps.
    // Give an explicit check more time at the same 1 mm/s, three-step
    // criterion. Ordinary poses still exit as soon as they are quiet.
    const settings = { max_steps: isRefine ? 24 : 144, ...message.settings, fallback_self_contact_mm: 1 };
    const report = JSON.parse(solver.certify(message.collision, message.cloth, JSON.stringify(settings)));
    if (!report.refusal && !(report.self_contact_mm > 0)) {
      throw new Error("The solver did not confirm cloth self-contact. Reload to update the pose checker.");
    }
    postMessage({ type: isRefine ? "refined" : "certified", id, report, seconds: (performance.now() - t0) / 1000 });
  } catch (error) {
    postMessage({ type: isRefine ? "refine_error" : "error", id, message: String(error?.message ?? error) });
  }
};
