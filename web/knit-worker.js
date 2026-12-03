// Local-only worker for Knitting & Programmed Continuous Yarn Dyeing (FTX-K18).
// No pattern, image, or yarn data ever leaves the browser.
import init, * as ftx from "./pkg/ftx_wasm.js?v=2026-11-30.1";

const EXPECTED_WASM_STAMP = "ftx-wasm-interface/2026-11-30.1";
let loadFailure = null;

const ready = init({ module_or_path: new URL("./pkg/ftx_wasm_bg.wasm?v=2026-11-30.1", import.meta.url) }).then(() => {
  if ((typeof ftx.initSync === "function" || "wasm_interface_stamp" in ftx) &&
      (typeof ftx.wasm_interface_stamp !== "function" || ftx.wasm_interface_stamp() !== EXPECTED_WASM_STAMP)) {
    throw new Error("Stale web/pkg bundle: rebuild web/pkg via ./tools/build_web.sh");
  }
  if (typeof ftx.knit_swatch_json !== "function" ||
      typeof ftx.knit_panel_preview_json !== "function" ||
      typeof ftx.knit_inspect_json !== "function" ||
      typeof ftx.knit_export_json !== "function" ||
      typeof ftx.knit_shape_json !== "function" ||
      typeof ftx.knit_body_json !== "function" ||
      typeof ftx.knit_drape_json !== "function" ||
      typeof ftx.knit_pullover_json !== "function" ||
      typeof ftx.knit_shell_json !== "function" ||
      typeof ftx.knit_anny_shell_json !== "function" ||
      typeof ftx.dye_optimize_json !== "function" ||
      typeof ftx.dye_export_json !== "function" ||
      typeof ftx.dye_swatch_json !== "function") {
    throw new Error("Knitting & dyeing WASM exports missing from web/pkg: rebuild via ./tools/build_web.sh");
  }
  postMessage({ type: "ready" });
}).catch((error) => {
  loadFailure = error;
  postMessage({ type: "loadError", message: String(error?.message || error) });
});

self.onmessage = async ({ data: msg }) => {
  const kind = msg.type === "shape" || msg.type === "measured"
    ? "export"
    : msg.type === "dye_swatch"
      ? "dye_export"
      : msg.type === "shell_explicit" || msg.type === "shell_anny"
        ? "shell"
        : msg.type;
  try {
    await ready;
    if (loadFailure) throw loadFailure;
    let raw;
    if (msg.type === "swatch") {
      raw = ftx.knit_swatch_json(JSON.stringify(msg.payload));
    } else if (msg.type === "panel") {
      raw = ftx.knit_panel_preview_json(JSON.stringify(msg.payload));
    } else if (msg.type === "inspect") {
      raw = ftx.knit_inspect_json(JSON.stringify(msg.payload));
    } else if (msg.type === "export") {
      raw = ftx.knit_export_json(JSON.stringify(msg.payload));
    } else if (msg.type === "shape") {
      raw = ftx.knit_shape_json(JSON.stringify(msg.payload));
    } else if (msg.type === "outline") {
      if (typeof ftx.knit_outline_json !== "function") {
        throw new Error("The loaded engine has no outline drafter. Rebuild web/pkg via ./tools/build_web.sh");
      }
      raw = ftx.knit_outline_json(JSON.stringify(msg.payload));
    } else if (msg.type === "measured") {
      raw = ftx.knit_body_json(JSON.stringify(msg.payload), msg.model_bytes || new Uint8Array());
    } else if (msg.type === "drape") {
      raw = ftx.knit_drape_json(JSON.stringify(msg.payload), msg.model_bytes || new Uint8Array());
    } else if (msg.type === "surface") {
      if (typeof ftx.knit_surface_json !== "function") {
        throw new Error("The loaded engine has no 3D stitch-surface mesher. Rebuild web/pkg via ./tools/build_web.sh");
      }
      raw = ftx.knit_surface_json(JSON.stringify(msg.payload));
    } else if (msg.type === "pullover") {
      raw = ftx.knit_pullover_json(JSON.stringify(msg.payload));
    } else if (msg.type === "shell_explicit") {
      raw = ftx.knit_shell_json(String(msg.source_json ?? ""));
    } else if (msg.type === "shell_anny") {
      raw = ftx.knit_anny_shell_json(
        msg.model_bytes || new Uint8Array(),
        String(msg.accepted_report_json ?? ""),
        JSON.stringify(msg.payload),
      );
    } else if (msg.type === "dye") {
      raw = ftx.dye_optimize_json(JSON.stringify(msg.payload));
    } else if (msg.type === "dye_export") {
      raw = ftx.dye_export_json(JSON.stringify(msg.payload));
    } else if (msg.type === "dye_swatch") {
      raw = ftx.dye_swatch_json(JSON.stringify(msg.payload));
    } else {
      throw new Error(`Unknown knit worker command: ${msg.type}`);
    }
    const env = JSON.parse(raw);
    if (!env.ok) {
      const code = env.refusal?.code || "refused";
      const message = env.refusal?.message || "operation refused";
      postMessage({ type: "refusal", kind, request: msg.request, code, message, refusal: env.refusal });
      return;
    }
    const resultPrefix = '{"ok":true,"result":';
    const resultJson = msg.type === "surface" && raw.startsWith(resultPrefix) && raw.endsWith("}")
      ? raw.slice(resultPrefix.length, -1)
      : undefined;
    postMessage({
      type: "result",
      request: msg.request,
      kind,
      result: env.result,
      ...(resultJson !== undefined ? { result_json: resultJson } : {}),
    });
  } catch (error) {
    postMessage({ type: "error", kind, request: msg?.request, message: String(error?.message || error) });
  }
};
