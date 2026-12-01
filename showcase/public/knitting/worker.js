// The knitting page's shape-studio worker: the staged ftx-wasm (/workbench/pkg), asked to knit the reader's outline
// (knit_outline_json) and then to run the result through the hand-knitting machine model (knit_export_json, whose
// VM report the page shows). Nothing leaves the browser. Protocol: {type, request, payload} -> ready | loadError |
// result | refusal | error (components/site/workerEngine.ts).
import init, * as ftx from "/workbench/pkg/ftx_wasm.js";

const NEEDED = ["knit_outline_json", "knit_export_json"];
let loadFailure = null;

const ready = init({ module_or_path: "/workbench/pkg/ftx_wasm_bg.wasm" }).then(() => {
  const missing = NEEDED.filter(name => typeof ftx[name] !== "function");
  if (missing.length) throw new Error(`the staged engine lacks ${missing.join(", ")}`);
  postMessage({ type: "ready", stamp: ftx.wasm_interface_stamp() });
}).catch(error => {
  loadFailure = error;
  postMessage({ type: "loadError", message: String(error?.message || error) });
});

const envelope = raw => {
  const reply = JSON.parse(raw);
  if (!reply.ok) throw Object.assign(new Error(reply.refusal?.message ?? "refused"), { code: reply.refusal?.code ?? "refused" });
  return reply.result;
};

self.onmessage = async ({ data: msg }) => {
  try {
    await ready;
    if (loadFailure) throw loadFailure;
    let result;
    if (msg.type === "outline") {
      const r = envelope(ftx.knit_outline_json(JSON.stringify(msg.payload)));
      result = { pattern_json: r.pattern_json, fidelity: r.fidelity, metadata: r.metadata, stitch_count: r.stitch_count };
    } else if (msg.type === "machine") {
      // The VM report for the page, and the export itself (chart, instructions, machine program) to download.
      const r = envelope(ftx.knit_export_json(JSON.stringify({ machine: "hand-knit", pattern_json: msg.payload.pattern_json })));
      result = { vm: r.vm_report, archive_base64: r.archive_base64 };
    } else {
      throw new Error(`unknown request ${msg.type}`);
    }
    postMessage({ type: "result", request: msg.request, result });
  } catch (error) {
    postMessage({ type: loadFailure ? "error" : "refusal", request: msg.request,
      code: loadFailure ? "engine_unavailable" : (error?.code ?? "refused"), message: String(error?.message || error) });
  }
};
