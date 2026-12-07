// "Check this pose": the live figure's cloth state handed to the production solver (ftx-wasm, the same engine the
// posing room and the workbenches run) in a worker. The worker resumes the garment's session exactly as the bake
// recorded it (the garment header's `source.session`, written by scripts/bake-live-garment.mjs: form, pattern,
// settings, pose, and the checkpointed state), then WebDrapeSession.certify moves the session's collision surface to
// the posed form and the cloth to the live positions, refuses a state that crosses the form, and otherwise settles it
// with projected Newton, the body still.
//
//   page -> worker  { type: "certify", header: "<garment header URL>", collision: Float32Array, cloth: Float32Array,
//                     settings? }
//   worker -> page  { type: "progress", line } | { type: "certified", report, seconds } | { type: "error", message }

const PKG = "/live/engine/wasm/";
let wasm = null;
const sessions = new Map();

async function bytes(url, gzipped) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`could not load ${url}`);
  const stream = gzipped ? r.body.pipeThrough(new DecompressionStream("gzip")) : r.body;
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

async function engine() {
  if (wasm) return wasm;
  postMessage({ type: "progress", line: "loading the production solver" });
  const module = await import(PKG + "ftx_wasm.js");
  globalThis.ftxProgress = () => {};
  let code;
  try { code = await bytes(PKG + "ftx_wasm_bg.wasm.gz", true); } catch { code = await bytes(PKG + "ftx_wasm_bg.wasm", false); }
  await module.default({ module_or_path: code });
  wasm = module;
  return wasm;
}

async function sha256(data) {
  const d = await crypto.subtle.digest("SHA-256", data);
  return Array.from(new Uint8Array(d), b => b.toString(16).padStart(2, "0")).join("");
}

async function session(headerUrl) {
  if (sessions.has(headerUrl)) return sessions.get(headerUrl);
  const w = await engine();
  postMessage({ type: "progress", line: "putting the sewn garment back on the form" });
  const header = await (await fetch(headerUrl)).json();
  const s = header.source?.session;
  if (!s) throw new Error("this garment has no recorded session to check against");
  const at = url => new URL(url, new URL(headerUrl, location.href)).href;
  const [formHeader, formBin, pattern, state] = await Promise.all([
    fetch(at(s.form_header)).then(r => r.text()),
    bytes(at(s.form_data), true),
    fetch(at(s.pattern)).then(r => r.text()),
    bytes(at(s.state), true),
  ]);
  if (state.byteLength !== 8 * s.state_count || (s.state_sha256 && await sha256(state) !== s.state_sha256)) {
    throw new Error("the recorded session state does not match its header");
  }
  const resumed = w.WebDrapeSession.resume(formHeader, formBin, pattern, JSON.stringify(s.settings), s.left, s.right,
    new Float64Array(state.buffer, state.byteOffset, s.state_count));
  sessions.set(headerUrl, resumed);
  return resumed;
}

onmessage = async ({ data: message }) => {
  if (message?.type !== "certify") return;
  try {
    const s = await session(message.header);
    postMessage({ type: "progress", line: "the production solver is settling the pose" });
    const t0 = performance.now();
    const report = JSON.parse(s.certify(message.collision, message.cloth, JSON.stringify(message.settings ?? {})));
    postMessage({ type: "certified", report, seconds: (performance.now() - t0) / 1000 });
  } catch (error) {
    postMessage({ type: "error", message: String(error?.message ?? error) });
  }
};
