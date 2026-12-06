// The home page's live drafting worker: the staged ftx-wasm engine (/workbench/pkg, the one every workbench
// runs), fetched as its 7.6 MB gzip copy and unpacked here, then one full round per request. The newest round
// is kept so its export files can be downloaded byte for byte. Nothing leaves the browser.
// Protocol: {type, request, payload} -> progress | ready | loadError | result | refusal | error
// (components/site/workerEngine.ts).
import init, * as ftx from "/workbench/pkg/ftx_wasm.js";
import { draftRound } from "./draft.js";

const PKG = "/workbench/pkg/ftx_wasm_bg.wasm";
let loadFailure = null;
let last = null; // { key, round }

async function engineBytes() {
  // The gzip copy is a third of the size; browsers without DecompressionStream take the plain file.
  if (typeof DecompressionStream !== "function") return fetch(PKG);
  const packed = await fetch(`${PKG}.gz`);
  if (!packed.ok || !packed.body) return fetch(PKG);
  const total = Number(packed.headers.get("content-length")) || 7.6e6;
  let seen = 0, shown = 0;
  const counted = packed.body.pipeThrough(new TransformStream({
    transform(chunk, controller) {
      seen += chunk.byteLength;
      if (seen - shown > 250e3) { shown = seen; postMessage({ type: "progress", loaded: seen, total }); }
      controller.enqueue(chunk);
    },
  }));
  return new Response(counted.pipeThrough(new DecompressionStream("gzip")), { headers: { "Content-Type": "application/wasm" } });
}

const ready = engineBytes().then(bytes => init({ module_or_path: bytes })).then(() => {
  if (typeof ftx.run !== "function") throw new Error("the staged engine lacks run");
  postMessage({ type: "ready", stamp: ftx.wasm_interface_stamp() });
}).catch(error => {
  loadFailure = error;
  postMessage({ type: "loadError", message: String(error?.message || error) });
});

self.onmessage = async ({ data: msg }) => {
  try {
    await ready;
    if (loadFailure) throw loadFailure;
    const p = msg.payload;
    const key = `${p.program}@${p.stature}`;
    if (msg.type === "draft") {
      const t0 = performance.now();
      const [summary, round] = draftRound(ftx, p);
      summary.engine_ms = performance.now() - t0;
      last?.round.free();
      last = { key, round };
      postMessage({ type: "result", request: msg.request, result: summary });
    } else if (msg.type === "file") {
      if (last?.key !== key) {
        const [, round] = draftRound(ftx, p);
        last?.round.free();
        last = { key, round };
      }
      const bytes = last.round.file(p.name);
      if (!bytes) throw new Error(`no file named ${p.name}`);
      postMessage({ type: "result", request: msg.request, result: { name: p.name, bytes } }, [bytes.buffer]);
    } else throw new Error(`unknown request ${msg.type}`);
  } catch (error) {
    postMessage({ type: loadFailure ? "error" : "refusal", request: msg.request, code: loadFailure ? "engine_unavailable" : "refused",
      message: String(error?.message || error) });
  }
};
