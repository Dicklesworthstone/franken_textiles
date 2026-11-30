import init, * as wasm from "../workbench/pkg/ftx_wasm.js";

let ready;
let fingerprint = null;
const moduleUrl = new URL("../workbench/pkg/ftx_wasm_bg.wasm", import.meta.url);

/** Hash actual solver inputs when a caller needs to replay a recorded refusal. Missing Web Crypto only
 * disables reuse; it must never prevent an ordinary live solve. */
export async function fingerprintBytes(bytes) {
  try {
    const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes);
    return Array.from(new Uint8Array(digest), v => v.toString(16).padStart(2, "0")).join("");
  } catch {
    return null;
  }
}

async function load(identify) {
  if (typeof DecompressionStream === "function") {
    try {
      const packed = await fetch(moduleUrl.href + ".gz");
      if (!packed.ok || !packed.body) throw Error("Compressed module unavailable.");
      const response = new Response(packed.body.pipeThrough(new DecompressionStream("gzip")), { headers: { "Content-Type": "application/wasm" } });
      const digest = identify ? response.clone().arrayBuffer().then(fingerprintBytes).catch(() => null) : null;
      await init({ module_or_path: response });
      fingerprint = digest ? await digest : null;
      return wasm;
    } catch {
      // A failed streaming compile or cache write can still succeed with a fresh buffered response.
    }
  }
  const raw = await fetch(moduleUrl, { cache: "no-store" });
  if (!raw.ok) throw Error("The studio engine could not be downloaded.");
  const bytes = await raw.arrayBuffer();
  const digest = identify ? fingerprintBytes(bytes) : null;
  await init({ module_or_path: bytes });
  fingerprint = digest ? await digest : null;
  return wasm;
}

export function getStudioEngine({ identify = false } = {}) {
  ready ??= load(identify).catch(error => {
    ready = undefined;
    throw error;
  });
  return ready;
}

/** SHA-256 of the exact initialized WASM bytes, or null if identification was not requested/available. */
export const studioEngineSha256 = () => fingerprint;
