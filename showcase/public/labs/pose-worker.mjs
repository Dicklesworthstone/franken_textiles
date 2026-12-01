// The posing room's solver, off the main thread: it sews and drapes the bolero onto the baked form with
// the arms in the pose the page asks for, using the production cloth solver compiled to WebAssembly. The
// page poses the form itself (it reads the same baked body); this worker only does the cloth. After a sew
// the worker keeps that session, so the page can move the arms under the sewn jacket with the solver's
// checked moving-body step instead of sewing it on again.
//
//   page -> worker   { type: "sew", body, pattern, fit, settings, left, right, fabric? }   (URL stems, settings, degrees;
//                       `fabric` replaces the pattern's fabric values: {name, areal_g_m2, bending_Nm, tensile_N_m})
//                    { type: "move", left, right, seconds }   (from the session's present pose, over `seconds`)
//                    { type: "live", left, right }   (live: walk the arms toward this pose, posting every step)
//                    { type: "stop" }   (live: stop after the step being solved; the session stays where it is)
//   worker -> page   { type: "progress", line }
//                    { type: "sewn", left, right, seconds, summary, cloth, triangles, flat, frames }
//                    { type: "failed", left, right, message }
//                    { type: "moved", left, right, seconds, samples }   (samples: [t, xyz...] per accepted substep)
//                    { type: "move-failed", left, right, message }   (the session is unchanged)
//                    { type: "state", left, right, cloth, wall, clothTime, speed, substeps, settling }   (live: one step)
//                    { type: "rest", left, right }   (live: the cloth is quiet at the target, or settling hit its cap)
//                    { type: "live-failed", left, right, message }   (live: the step was refused; the session is unchanged)
//
// Live mode. Each step asks the solver for LIVE_STEP_S of cloth time with the arms moved at most LIVE_SPEED_DEG_S x
// LIVE_STEP_S toward the target (session.advance: the same checked moving-body step as a move), and posts the
// cloth as soon as that step is accepted. A new target replaces the old one between steps. At the target the
// steps continue with the arms still (the cloth swings and settles) until no cloth point moved faster than
// QUIET_M_S over the step, or SETTLE_CAP steps passed.
//
// A page that wants another pose while a sew is running terminates this worker and starts a new one.
// Positions are xyz in metres in the solver's frame (z up, the wearer facing -y).
// The threaded engine where the page is cross-origin isolated (studio-engine-threads.mjs falls back to the
// single-threaded one by itself).
import { getStudioEngine, solverThreads, studioEngineSha256, fingerprintBytes } from "./studio-engine-threads.mjs";

self.ftxProgress = line => postMessage({ type: "progress", line });

const cache = new Map();
async function load(url, read) {
  if (!cache.has(url)) {
    cache.set(url, fetch(url).then(async response => {
      if (!response.ok || !response.body) throw Error(`Could not load ${url}`);
      return read(response);
    }));
  }
  return cache.get(url);
}
const text = url => load(url, response => response.text());
const gunzipped = url => load(url, async response =>
  new Uint8Array(await new Response(response.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()));

// These are the exact arguments passed to posed(), including the decompressed body bytes. The hash of
// the engine comes from its actual initializer, never a later fetch or the reusable interface stamp.
async function sourceHashes(header, data, pattern, fit, settings) {
  const encoder = new TextEncoder();
  const names = ["body_header", "body_data", "pattern", "fit", "settings"];
  const values = await Promise.all([header, data, pattern, fit, settings]
    .map(value => fingerprintBytes(typeof value === "string" ? encoder.encode(value) : value)));
  const hashes = { wasm: studioEngineSha256(), ...Object.fromEntries(names.map((name, i) => [name, values[i]])) };
  return Object.values(hashes).every(hash => typeof hash === "string" && /^[a-f0-9]{64}$/.test(hash)) ? hashes : null;
}

function recordedRefusal(record, sources, settings, left, right) {
  try {
    return !!sources && record?.schema === "ftx-pose-sewn/1" && record.left === left && record.right === right
      && JSON.stringify(record.settings) === settings
      && typeof record.refused === "string" && /^refused \(not_converged\):/.test(record.refused)
      && record.refused.length <= 32768
      && Object.entries(sources).every(([name, hash]) => record.source_sha256?.[name] === hash);
  } catch {
    return false;
  }
}

// The last sewn session, kept for moves. A recorded fresh-sew refusal never applies to a move from it.
let session = null;

async function sew({ body, pattern, fit, settings, left, right, recorded, previousRefusal, fabric }) {
  live = null;
  postMessage({ type: "progress", line: "loading the solver" });
  // Optional recorded evidence may arrive alongside the engine, but must never delay live sewing.
  let baked = null;
  if (recorded && !fabric) text(recorded).then(JSON.parse).then(record => { baked = record; }).catch(() => {});
  const [wasm, header, data, basePattern, fitText] = await Promise.all([
    getStudioEngine({ identify: true }), text(body + ".json"), gunzipped(body + ".bin.gz"), text(pattern), text(fit),
  ]);
  // Another fabric: the same pattern with its fabric values replaced (the solver reads areal density, tensile and
  // bending stiffness from them).
  const patternText = fabric ? JSON.stringify({ ...JSON.parse(basePattern), fabric: { ...JSON.parse(basePattern).fabric, ...fabric } }) : basePattern;
  if (fabric) postMessage({ type: "progress", line: `cloth: ${fabric.name}, ${fabric.areal_g_m2} g/m², bending ${fabric.bending_Nm} N·m` });
  const settingsText = JSON.stringify(settings ?? {});
  const sources = await sourceHashes(header, data, patternText, fitText, settingsText);
  const known = [previousRefusal, baked].find(record => recordedRefusal(record, sources, settingsText, left, right));
  if (known) {
    postMessage({ type: "failed", left, right, message: known.refused, refusal: known, reused: true });
    return;
  }
  const threads = solverThreads();
  postMessage({ type: "progress", line: threads > 1 ? `solver ready on ${threads} threads` : "solver ready" });
  postMessage({ type: "progress", line: `placing the pieces round the arms at ${left}° and ${right}°` });
  const began = performance.now();
  let sewn;
  try {
    sewn = wasm.WebDrapeSession.posed(header, data, patternText, fitText, settingsText, left, right);
  } catch (error) {
    const message = String(error?.message ?? error);
    const refusal = { schema: "ftx-pose-sewn/1", wasm_interface_stamp: wasm.wasm_interface_stamp(),
      settings: settings ?? {}, left, right, source_sha256: sources, refused: message };
    // Cache deterministic numerical nonconvergence only. Download failures, worker crashes, traps
    // and other transient failures must still be retried, and a missing fingerprint disables reuse.
    postMessage({ type: "failed", left, right, message,
      refusal: recordedRefusal(refusal, sources, settingsText, left, right) ? refusal : undefined });
    return;
  }
  const seconds = (performance.now() - began) / 1000;
  const summary = JSON.parse(sewn.summary());
  const cloth = sewn.cloth(), triangles = sewn.cloth_triangles(), flat = sewn.cloth_pattern_mm();
  // The whole fold-up, from the flat pieces on the board to the hung jacket.
  const frames = sewn.replay();
  session?.free();
  session = sewn;
  at = [left, right];
  lastCloth = cloth.slice();
  postMessage({ type: "sewn", left, right, seconds, summary, cloth, triangles, flat, frames },
    [cloth.buffer, triangles.buffer, flat.buffer, frames.buffer]);
}

function move({ left, right, seconds }) {
  if (!session) {
    postMessage({ type: "move-failed", left, right, message: "nothing is sewn yet" });
    return;
  }
  const began = performance.now();
  try {
    const samples = session.advance(left, right, seconds);
    at = [left, right];
    lastCloth = samples.slice(samples.length - lastCloth.length);
    postMessage({ type: "moved", left, right, seconds: (performance.now() - began) / 1000, samples }, [samples.buffer]);
  } catch (error) {
    postMessage({ type: "move-failed", left, right, message: String(error?.message ?? error) });
  }
}

// ---- Live mode -----------------------------------------------------------------------------------------------
// 50°/s is an arm raised at an everyday pace. Measured 2026-12-01 in Node (one thread, lined wool, 35° -> 80° then
// settling): 1.5°, 3° and 5° a step took 84, 69 and 72 s in all; 2.5° keeps the updates frequent.
const LIVE_STEP_S = 0.05, LIVE_SPEED_DEG_S = 50, QUIET_M_S = 0.004, SETTLE_CAP = 40;
// The session's present pose and cloth (solver frame), the target being walked to, and whether the loop runs.
let at = [35, 35], lastCloth = new Float32Array(0), live = null, looping = false;
const toward = (from, to) => from + Math.max(-LIVE_SPEED_DEG_S * LIVE_STEP_S, Math.min(LIVE_SPEED_DEG_S * LIVE_STEP_S, to - from));
const yieldToMessages = () => new Promise(resolve => setTimeout(resolve, 0));

async function liveLoop() {
  if (looping) return;
  looping = true;
  let settled = 0, clothTime = 0;
  while (session && live) {
    const target = live.target;
    const next = [toward(at[0], target[0]), toward(at[1], target[1])];
    const still = next[0] === at[0] && next[1] === at[1];
    settled = still ? settled + 1 : 0;
    const began = performance.now();
    let samples;
    try {
      samples = session.advance(next[0], next[1], LIVE_STEP_S);
    } catch (error) {
      live = null;
      postMessage({ type: "live-failed", left: next[0], right: next[1], message: String(error?.message ?? error) });
      break;
    }
    const wall = (performance.now() - began) / 1000;
    const n = lastCloth.length, stride = n + 1, substeps = samples.length / stride;
    const cloth = samples.slice(samples.length - n);
    let fastest = 0;
    for (let i = 0; i < n; i += 3) {
      const dx = cloth[i] - lastCloth[i], dy = cloth[i + 1] - lastCloth[i + 1], dz = cloth[i + 2] - lastCloth[i + 2];
      fastest = Math.max(fastest, Math.hypot(dx, dy, dz));
    }
    const speed = fastest / LIVE_STEP_S;
    at = next;
    lastCloth = cloth.slice();
    clothTime += LIVE_STEP_S;
    postMessage({ type: "state", left: at[0], right: at[1], cloth, wall, clothTime, speed, substeps, settling: still }, [cloth.buffer]);
    if (still && (speed < QUIET_M_S || settled >= SETTLE_CAP)) {
      live = null;
      postMessage({ type: "rest", left: at[0], right: at[1], quiet: speed < QUIET_M_S, speed, clothTime });
      break;
    }
    await yieldToMessages();
  }
  looping = false;
}

self.onmessage = ({ data }) => {
  if (data.type === "sew") {
    sew(data).catch(error => postMessage({ type: "failed", left: data.left, right: data.right, message: String(error?.message ?? error) }));
  } else if (data.type === "move") {
    move(data);
  } else if (data.type === "live") {
    if (!session) {
      postMessage({ type: "live-failed", left: data.left, right: data.right, message: "nothing is sewn yet" });
      return;
    }
    live = { target: [data.left, data.right] };
    liveLoop();
  } else if (data.type === "stop") {
    live = null;
  }
};
