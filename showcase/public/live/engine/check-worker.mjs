// "Check this pose": the live figure's cloth state handed to the production solver (ftx-wasm, the same engine the
// posing room and the workbenches run) in a worker. The worker resumes the garment's session exactly as the bake did
// (scripts/bake-live-garment.mjs: the posing room's precomputed opening, its pattern, cloth and settings), then
// WebDrapeSession.certify moves the session's collision surface to the posed form and the cloth to the live
// positions, refuses a state that crosses the form, and otherwise settles it with projected Newton, the body still.
//
//   page -> worker  { type: "certify", record, collision: Float32Array, cloth: Float32Array, settings? }
//   worker -> page  { type: "progress", line } | { type: "certified", report, seconds } | { type: "error", message }

const PKG = "/live/engine/wasm/";
let wasm = null;
const sessions = new Map();

async function gunzipped(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`could not load ${url}`);
  return new Uint8Array(await new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
}

async function engine() {
  if (wasm) return wasm;
  postMessage({ type: "progress", line: "loading the production solver" });
  const module = await import(PKG + "ftx_wasm.js");
  globalThis.ftxProgress = () => {};
  let bytes;
  try { bytes = await gunzipped(PKG + "ftx_wasm_bg.wasm.gz"); } catch { bytes = new Uint8Array(await (await fetch(PKG + "ftx_wasm_bg.wasm")).arrayBuffer()); }
  await module.default({ module_or_path: bytes });
  wasm = module;
  return wasm;
}

async function session(recordUrl) {
  if (sessions.has(recordUrl)) return sessions.get(recordUrl);
  const w = await engine();
  postMessage({ type: "progress", line: "putting the sewn jacket back on the form" });
  const record = await (await fetch(recordUrl)).json();
  const [formHeader, formBin, patternText, state] = await Promise.all([
    fetch("/exhibits/pose/child-520.json").then(r => r.text()),
    gunzipped("/exhibits/pose/child-520.bin.gz"),
    fetch("/exhibits/poses/bolero-start.json").then(r => r.text()),
    gunzipped(recordUrl.replace(/\.json$/, ".state.bin.gz")),
  ]);
  const pattern = record.fabric ? JSON.stringify({ ...JSON.parse(patternText), fabric: { ...JSON.parse(patternText).fabric, ...record.fabric } }) : patternText;
  const s = w.WebDrapeSession.resume(formHeader, formBin, pattern, JSON.stringify(record.settings), record.left, record.right,
    new Float64Array(state.buffer, state.byteOffset, state.byteLength / 8));
  sessions.set(recordUrl, s);
  return s;
}

onmessage = async ({ data }) => {
  if (data?.type !== "certify") return;
  try {
    const s = await session(data.record);
    postMessage({ type: "progress", line: "the production solver is settling the pose" });
    const t0 = performance.now();
    const report = JSON.parse(s.certify(data.collision, data.cloth, JSON.stringify(data.settings ?? {})));
    postMessage({ type: "certified", report, seconds: (performance.now() - t0) / 1000 });
  } catch (error) {
    postMessage({ type: "error", message: String(error?.message ?? error) });
  }
};
