// Run live Rust/WASM `dye_optimize_json` side-by-side for Circular Tube vs Flatbed Boustrophedon.
import { getStudioEngine } from "./studio-engine.mjs";

export function solveDyePair(ftx, request) {
  const base = {
    machine: request.machine,
    wearer_age_class: "child3_to14",
    regime: request.motif === "horizon" ? "regime1_a_stripes" : "regime1_b_circular_pooling",
    width: request.width,
    height: request.height,
    srgb_u8: request.srgb_u8,
    grid: [request.height, request.width],
    drift_eps: request.drift_eps,
    drift_sigma_eta: request.drift_sigma_eta,
    wick_mm: request.wick_mm,
    max_iters: 18,
  };
  const circEnv = JSON.parse(ftx.dye_optimize_json(JSON.stringify({ ...base, is_circular: true })));
  if (!circEnv.ok) {
    throw new Error(circEnv.refusal?.message || "Circular dye optimization refused.");
  }
  const flatEnv = JSON.parse(ftx.dye_optimize_json(JSON.stringify({ ...base, is_circular: false })));
  if (!flatEnv.ok) {
    throw new Error(flatEnv.refusal?.message || "Flatbed dye optimization refused.");
  }
  return {
    circular: circEnv.result,
    flatbed: flatEnv.result,
  };
}

if (typeof DedicatedWorkerGlobalScope !== "undefined" && self instanceof DedicatedWorkerGlobalScope) {
  let latest;
  self.onmessage = async ({ data }) => {
    latest = data.id;
    const ftx = await getStudioEngine().catch((error) => {
      if (latest === data.id) {
        self.postMessage({ id: data.id, loadError: error instanceof Error ? error.message : String(error) });
      }
      return null;
    });
    if (!ftx || latest !== data.id) return;
    try {
      const result = solveDyePair(ftx, data.request);
      if (latest === data.id) self.postMessage({ id: data.id, result });
    } catch (error) {
      if (latest === data.id) {
        self.postMessage({ id: data.id, error: error instanceof Error ? error.message : String(error) });
      }
    }
  };
}
