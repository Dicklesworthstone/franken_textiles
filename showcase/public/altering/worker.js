// The altering page's engine worker: the staged ftx-wasm (/workbench/pkg), the bolero drafted once and kept,
// and every request a full replay of the reader's steps on it (each alteration takes milliseconds; the round
// that checks the result about a second). Nothing leaves the browser. Protocol: {type, request, payload} ->
// ready | loadError | result | refusal | error (components/site/workerEngine.ts).
import init, * as ftx from "/workbench/pkg/ftx_wasm.js";
import { draft, replay } from "./steps.js";

const NEEDED = ["run", "alter_pattern"];
let loadFailure = null;
let base = null;

const ready = init({ module_or_path: "/workbench/pkg/ftx_wasm_bg.wasm" }).then(() => {
  const missing = NEEDED.filter(name => typeof ftx[name] !== "function");
  if (missing.length) throw new Error(`the staged engine lacks ${missing.join(", ")}`);
  postMessage({ type: "ready", stamp: ftx.wasm_interface_stamp() });
}).catch(error => {
  loadFailure = error;
  postMessage({ type: "loadError", message: String(error?.message || error) });
});

self.onmessage = async ({ data: msg }) => {
  try {
    await ready;
    if (loadFailure) throw loadFailure;
    if (msg.type !== "replay") throw new Error(`unknown request ${msg.type}`);
    base ??= draft(ftx);
    const result = replay(ftx, base, msg.payload.ops);
    // A refused step is the engine's answer in its own words, not a failure of the page.
    if (result.refusedAt !== undefined) {
      postMessage({ type: "refusal", request: msg.request, code: `step ${result.refusedAt + 1}`, message: result.message });
      return;
    }
    postMessage({ type: "result", request: msg.request, result });
  } catch (error) {
    postMessage({ type: loadFailure ? "error" : "refusal", request: msg.request, code: loadFailure ? "engine_unavailable" : "refused",
      message: String(error?.message || error) });
  }
};
