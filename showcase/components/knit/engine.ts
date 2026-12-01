// The knitting page talks to the same worker the knitting workbench uses (web/knit-worker.js, staged at
// /workbench/knit-worker.js with the engine it was built for), so the page runs the published engine and
// nothing else. The worker is created on the first request: until then the page shows baked results.
import { createWorkerEngine } from "../site/workerEngine";

export type { EngineReply, EngineState } from "../site/workerEngine";

const engine = createWorkerEngine("/workbench/knit-worker.js");
export const { runEngine, latest, engineState, engineFailure, onEngineState } = engine;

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
