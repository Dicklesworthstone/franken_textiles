// The knitting page's shape-studio worker: the staged ftx-wasm (/workbench/pkg), asked to knit the reader's outline
// (knit_outline_json) and then to run the result through the selected machine model (knit_export_json, whose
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
      // A hand-drawn shape ({auto: true, request}) is tried upright, then a quarter-turn each way, then upside down
      // (the courses then run across the drawing); the first the engine knits is returned with its turn, and the
      // upright refusal is kept so the page can say why it turned the shape.
      const auto = msg.payload.auto === true, request = auto ? msg.payload.request : msg.payload;
      const turn = (pts, q) => pts.map(([x, y]) => q === 1 ? [-y, x] : q === 2 ? [-x, -y] : q === 3 ? [y, -x] : [x, y]);
      let first = null;
      for (const q of auto ? [0, 1, 3, 2] : [0]) {
        const outline = turn(request.panel.outline_mm, q);
        try {
          const r = envelope(ftx.knit_outline_json(JSON.stringify({ ...request, panel: { ...request.panel, outline_mm: outline } })));
          result = { pattern_json: r.pattern_json, fidelity: r.fidelity, metadata: r.metadata, stitch_count: r.stitch_count, texture_report: r.texture_report ?? null,
            turn: q, outline, upright_refusal: q ? first?.message ?? null : null };
          break;
        } catch (error) {
          first ??= error;
        }
      }
      if (!result) {
        if (auto) first.message = `${first.message} (Turned a quarter either way or upside down, it was refused too.)`;
        throw first;
      }
    } else if (msg.type === "pieces") {
      // A garment's pieces ({name: request}), each knitted from its outline as drawn; the first refusal names its piece.
      result = {};
      for (const [name, request] of Object.entries(msg.payload)) {
        try {
          const r = envelope(ftx.knit_outline_json(JSON.stringify(request)));
          result[name] = { pattern_json: r.pattern_json, fidelity: r.fidelity, stitch_count: r.stitch_count };
        } catch (error) {
          error.message = `the ${name.replace(/_/g, " ")}: ${error.message}`;
          throw error;
        }
      }
    } else if (msg.type === "machine") {
      // The VM report for the page, and the export itself (chart, instructions, machine program) to download.
      const r = envelope(ftx.knit_export_json(JSON.stringify({ machine: msg.payload.machine ?? "hand-knit", pattern_json: msg.payload.pattern_json })));
      result = { vm: r.vm_report, archive_base64: r.archive_base64, machine: r.machine,
        pattern_sha256: r.pattern_sha256, backend_export_refusal: r.backend_export_refusal ?? null, files: r.files };
    } else if (msg.type === "inspect") {
      // Keep inspection optional for an older staged bundle; its absence cannot invalidate a usable outline/export.
      if (typeof ftx.knit_inspect_json !== "function") throw new Error("The staged engine does not include yarn inspection. Update the browser engine to show these estimates.");
      result = envelope(ftx.knit_inspect_json(JSON.stringify(msg.payload)));
    } else if (msg.type === "surface") {
      // Stitch-centre 3D continuum mesh from ftx-drape::knit::mesh_knit_doc; optional on older staged bundles.
      if (typeof ftx.knit_surface_json !== "function") throw new Error("The staged engine does not include 3D knit surface meshing. Update the browser engine to inspect live 3D stitch surfaces.");
      result = envelope(ftx.knit_surface_json(JSON.stringify(msg.payload)));
    } else {
      throw new Error(`unknown request ${msg.type}`);
    }
    postMessage({ type: "result", request: msg.request, result });
  } catch (error) {
    postMessage({ type: loadFailure ? "error" : "refusal", request: msg.request,
      code: loadFailure ? "engine_unavailable" : (error?.code ?? "refused"), message: String(error?.message || error) });
  }
};
