// The threaded studio engine: the same solver built with the `threads` feature, whose element, energy,
// contact-pair, Hessian-assembly and sparse-factorization work runs on a pool of Web Workers (results are bit
// for bit the single-threaded engine's). It needs shared memory, which a browser grants only to a
// cross-origin isolated page (see public/_headers), so a worker loads it only when `self.crossOriginIsolated`
// and the device has cores to spare: a pool of one thread was about 5 % slower than the single-threaded
// engine (Chrome, posing-room sew). If it cannot start, the caller gets the single-threaded engine instead.
// Call from a worker: the pool's threads block while they wait.
import { getStudioEngine as getSingleThreaded, studioEngineSha256 as singleSha256, fingerprintBytes } from "./studio-engine.mjs";
export { fingerprintBytes } from "./studio-engine.mjs";

let ready;
let threads = 0;
let fingerprint = null;
const moduleUrl = new URL("../workbench/pkg-threads/ftx_wasm_bg.wasm", import.meta.url);

async function compressed() {
  if (typeof DecompressionStream !== "function") return moduleUrl;
  const packed = await fetch(moduleUrl.href + ".gz");
  if (!packed.ok || !packed.body) return moduleUrl;
  return new Response(packed.body.pipeThrough(new DecompressionStream("gzip")), { headers: { "Content-Type": "application/wasm" } });
}

// One core stays with the page; past six the solve gets no faster (measured on an 8-core machine). Safari's
// engine (WebKit) gets none: in macOS 26.2 the pool never starts and can block the worker for good (web/worker.js).
const webkit = /AppleWebKit/.test(navigator.userAgent) && !/Chrom(e|ium)/.test(navigator.userAgent);
const poolSize = () => webkit ? 0 : Math.min(6, (navigator.hardwareConcurrency || 4) - 1);

// The engine may grow to 4 GiB for an adult's garment in the workbench. The posing room's bolero needs far
// less, and a phone may refuse to reserve that much address space, so this page asks for 1 GiB at most.
const sharedMemory = () => new WebAssembly.Memory({ initial: 1024, maximum: 16384, shared: true });

async function load(identify) {
  const count = poolSize();
  if (count < 2) throw Error("no solver pool here");
  const wasm = await import("../workbench/pkg-threads/ftx_wasm.js");
  let source = await compressed();
  let digest = null;
  if (identify) {
    if (!(source instanceof Response)) {
      source = await fetch(source, { cache: "no-store" });
      if (!source.ok) throw Error("The threaded studio engine could not be downloaded.");
    }
    digest = source.clone().arrayBuffer().then(fingerprintBytes).catch(() => null);
  }
  await wasm.default({ module_or_path: source, memory: sharedMemory() });
  await wasm.initThreadPool(count);
  fingerprint = digest ? await digest : null;
  threads = count;
  return wasm;
}

/** The engine, threaded when this context can share memory, has two cores to spare and the pool starts,
 * else single-threaded. Identification follows the engine actually selected, including fallback. */
export function getStudioEngine({ identify = false } = {}) {
  ready ??= (self.crossOriginIsolated ? load(identify) : Promise.reject(Error("not cross-origin isolated")))
    .catch(() => {
      threads = 0;
      return getSingleThreaded({ identify });
    })
    .catch(error => {
      ready = undefined;
      throw error;
    });
  return ready;
}

/** Solver threads in use: 0 for the single-threaded engine (known once getStudioEngine has resolved). */
export const solverThreads = () => threads;
/** SHA-256 of the actual initialized engine; serial and threaded receipts remain distinct. */
export const studioEngineSha256 = () => threads ? fingerprint : singleSha256();
