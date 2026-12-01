// The measuring page's engine worker: the staged ftx-wasm (/workbench/pkg, the same engine the workbenches
// run), kept loaded so a dragged point or a moved phone costs milliseconds. Every input is synthetic or typed
// by the reader; nothing leaves the browser. Protocol: {type, request, payload} -> ready | loadError |
// result | refusal | error (components/site/workerEngine.ts).
import init, * as ftx from "/workbench/pkg/ftx_wasm.js";

const NEEDED = ["form_fields", "run", "measurement_file", "triangulate", "WebPhoto"];
let loadFailure = null;
let photo = null;

const ready = init({ module_or_path: "/workbench/pkg/ftx_wasm_bg.wasm" }).then(() => {
  const missing = NEEDED.filter(name => typeof ftx[name] !== "function");
  if (missing.length) throw new Error(`the staged engine lacks ${missing.join(", ")}`);
  postMessage({ type: "ready", stamp: ftx.wasm_interface_stamp() });
}).catch(error => {
  loadFailure = error;
  postMessage({ type: "loadError", message: String(error?.message || error) });
});

const text = bytes => (bytes ? new TextDecoder().decode(bytes) : null);

function gate({ body, program, today, measuredOn }) {
  // The engine writes the dated measurement file (as the drafting workbench does for typed tape readings),
  // then runs the ordinary round on it: draft, flat checks, every export and the measurement gate.
  const file = ftx.measurement_file(JSON.stringify(body), measuredOn);
  const round = ftx.run(`{"body":{"mode":"file","measurements":${file}},"program":${JSON.stringify(program)},"style":{}}`, today, `${today}T00:00`);
  try {
    const page = JSON.parse(round.page());
    const measurements = JSON.parse(text(round.file("measurements.json")) ?? "{}");
    return { status: page.status, basis: page.basis, readiness: page.readiness, fused: measurements.fused ?? {} };
  } finally { round.free(); }
}

async function openPhoto(url) {
  if (photo?.url === url) return photo;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`the photograph could not load (${response.status})`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  photo?.handle.free();
  const handle = new ftx.WebPhoto(bytes, "a4");
  photo = { url, handle, scale: JSON.parse(handle.report()) };
  return photo;
}

self.onmessage = async ({ data: msg }) => {
  try {
    await ready;
    if (loadFailure) throw loadFailure;
    const p = msg.payload;
    let result;
    if (msg.type === "fields") result = JSON.parse(ftx.form_fields(JSON.stringify(p.args), p.today));
    else if (msg.type === "gate") {
      result = gate(p);
      // A new garment, height or age redrafts the list of what to measure as well.
      if (p.fields) result.fields = JSON.parse(ftx.form_fields(JSON.stringify(p.fields), p.today));
    }
    else if (msg.type === "photo") {
      const { handle, scale } = await openPhoto(p.url);
      const measured = JSON.parse(handle.measure(JSON.stringify(p.points), JSON.stringify(p.options)));
      result = { scale, record: measured.records[0] };
    } else if (msg.type === "triangulate") {
      result = JSON.parse(ftx.triangulate(p.input, p.noise));
      delete result.input;
    } else throw new Error(`unknown request ${msg.type}`);
    postMessage({ type: "result", request: msg.request, result });
  } catch (error) {
    // A refusal is the engine's answer in its own words (a stature outside the charts, an invalid file…).
    postMessage({ type: loadFailure ? "error" : "refusal", request: msg.request, code: loadFailure ? "engine_unavailable" : "refused",
      message: String(error?.message || error) });
  }
};
