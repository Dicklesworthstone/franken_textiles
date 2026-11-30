// The knitting page talks to the same worker the knitting workbench uses (web/knit-worker.js, staged at
// /workbench/knit-worker.js with the engine it was built for), so the page runs the published engine and
// nothing else. The worker is created on the first request: until then the page shows baked results.

export type EngineReply =
  | { ok: true; result: any; ms: number }
  | { ok: false; code: string; message: string; ms: number };

type Pending = { resolve: (r: EngineReply) => void; started: number };

let worker: Worker | null = null;
let failure: string | null = null;
let ready: Promise<void> | null = null;
let next = 1;
const pending = new Map<number, Pending>();
const listeners = new Set<(state: EngineState) => void>();

export type EngineState = "idle" | "loading" | "ready" | "failed";
let state: EngineState = "idle";
const setState = (s: EngineState) => { state = s; listeners.forEach(f => f(s)); };

export function engineState() { return state; }
export function engineFailure() { return failure; }
export function onEngineState(f: (s: EngineState) => void) { listeners.add(f); return () => { listeners.delete(f); }; }

function start(): Promise<void> {
  if (ready) return ready;
  setState("loading");
  ready = new Promise<void>((resolve, reject) => {
    // A worker that fails to load, or dies later (a crash, out of memory), answers every request still
    // waiting, so no control is left showing "working" for ever.
    const fail = (message: string) => {
      failure = message;
      setState("failed");
      reject(new Error(message));
      for (const [id, job] of pending) {
        pending.delete(id);
        job.resolve({ ok: false, code: "engine_unavailable", message, ms: performance.now() - job.started });
      }
    };
    try {
      worker = new Worker("/workbench/knit-worker.js", { type: "module" });
    } catch (e) {
      fail(String((e as Error)?.message ?? e));
      return;
    }
    worker.onmessage = ({ data }) => {
      if (data.type === "ready") { setState("ready"); resolve(); return; }
      if (data.type === "loadError") { fail(data.message); return; }
      const job = pending.get(data.request);
      if (!job) return;
      pending.delete(data.request);
      const ms = performance.now() - job.started;
      if (data.type === "result") job.resolve({ ok: true, result: data.result, ms });
      else job.resolve({ ok: false, code: data.code ?? "error", message: data.message ?? "the engine stopped", ms });
    };
    worker.onerror = (e) => fail(e.message || "the engine stopped");
  });
  return ready;
}

/** Runs one request; `type` is a knit-worker command ("panel", "swatch", "pullover", "dye", …). */
export async function runEngine(type: string, payload: unknown): Promise<EngineReply> {
  try { await start(); } catch { return { ok: false, code: "engine_unavailable", message: failure ?? "the engine could not start", ms: 0 }; }
  if (state === "failed" || !worker) return { ok: false, code: "engine_unavailable", message: failure ?? "the engine stopped", ms: 0 };
  const request = next++;
  return new Promise<EngineReply>(resolve => {
    // The time starts when the request is handed to the worker, after the engine has loaded.
    pending.set(request, { resolve, started: performance.now() });
    worker!.postMessage({ type, request, payload });
  });
}

/** Keeps only the newest call's answer: a slider moved twice must not show the first answer last. */
export function latest() {
  let ticket = 0;
  return async (type: string, payload: unknown): Promise<EngineReply | null> => {
    const mine = ++ticket;
    const reply = await runEngine(type, payload);
    return mine === ticket ? reply : null;
  };
}

/** Unpacks a file from an engine export archive (base64 ZIP, stored or deflated entries). */
export async function readArchive(base64: string, name: string): Promise<string | null> {
  const { zipEntries } = await import("./knitData");
  const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
  const entry = zipEntries(bytes).find(e => e.name === name);
  if (!entry) return null;
  if (entry.method === 0) return new TextDecoder().decode(entry.data);
  const stream = new Blob([entry.data as BlobPart]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return await new Response(stream).text();
}
