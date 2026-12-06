// A page's link to one engine worker (a module worker that loads the staged ftx-wasm and answers
// `{type, request, payload}` with `ready` | `loadError` | `result` | `refusal` | `error`). The worker is
// created on the first request: until then a page shows its precomputed results.

export type EngineReply =
  | { ok: true; result: any; ms: number }
  | { ok: false; code: string; message: string; ms: number };

export type EngineState = "idle" | "loading" | "ready" | "failed";

type Pending = { resolve: (r: EngineReply) => void; started: number };

export function createWorkerEngine(url: string) {
  let worker: Worker | null = null;
  let failure: string | null = null;
  let ready: Promise<void> | null = null;
  let next = 1;
  const pending = new Map<number, Pending>();
  const listeners = new Set<(state: EngineState) => void>();
  const progress = new Set<(loaded: number, total: number) => void>();
  let state: EngineState = "idle";
  const setState = (s: EngineState) => { state = s; listeners.forEach(f => f(s)); };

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
        worker = new Worker(url, { type: "module" });
      } catch (e) {
        fail(String((e as Error)?.message ?? e));
        return;
      }
      worker.onmessage = ({ data }) => {
        if (data.type === "progress") { progress.forEach(f => f(data.loaded, data.total)); return; }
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

  /** Runs one request; `type` is one of the worker's commands. */
  async function runEngine(type: string, payload: unknown): Promise<EngineReply> {
    try { await start(); } catch { return { ok: false, code: "engine_unavailable", message: failure ?? "the engine could not start", ms: 0 }; }
    if (state === "failed" || !worker) return { ok: false, code: "engine_unavailable", message: failure ?? "the engine stopped", ms: 0 };
    const request = next++;
    return new Promise<EngineReply>(resolve => {
      // The time starts when the request is handed to the worker, after the engine has loaded.
      pending.set(request, { resolve, started: performance.now() });
      worker!.postMessage({ type, request, payload });
    });
  }

  return {
    runEngine,
    engineState: () => state,
    engineFailure: () => failure,
    onEngineState(f: (s: EngineState) => void) { listeners.add(f); return () => { listeners.delete(f); }; },
    /** Download progress of the engine itself, from workers that report it (`{type: "progress", loaded, total}`). */
    onProgress(f: (loaded: number, total: number) => void) { progress.add(f); return () => { progress.delete(f); }; },
    /** Keeps only the newest call's answer: a slider moved twice must not show the first answer last. */
    latest() {
      let ticket = 0;
      return async (type: string, payload: unknown): Promise<EngineReply | null> => {
        const mine = ++ticket;
        const reply = await runEngine(type, payload);
        return mine === ticket ? reply : null;
      };
    },
  };
}
