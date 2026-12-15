// The posing room's solver, off the main thread: it sews and drapes the bolero onto the baked form with
// the arms in the pose the page asks for, using the production cloth solver compiled to WebAssembly. The
// page poses the form itself (it reads the same baked body); this worker only does the cloth. After a sew
// the worker keeps that session, so the page can walk the form (arms, trunk) under the sewn jacket with the
// solver's checked moving-body step instead of sewing it on again.
//
//   page -> worker   { type: "sew", body, pattern, fit, settings, left, right, fabric?, state? }   (URL stems, settings,
//                       degrees; `fabric` replaces the pattern's fabric values: {name, areal_g_m2, bending_Nm, tensile_N_m};
//                       `state` is a precomputed sew's stem to resume from instead of sewing, see resumeFrom)
//                    { type: "live", id, left, right, extra? }   (id is echoed on each step, rest and refusal;
//                       live: walk the arms, and the trunk's pose channels in the
//                       summary's order, toward this pose, posting every step)
//                    { type: "stop" }   (live: stop after the step being solved; the session stays where it is)
//   worker -> page   { type: "progress", line }
//                    { type: "sewn", left, right, seconds, resumed, summary, cloth, triangles, flat, frames }
//                       (resumed: from the state; `frames` is then empty and the summary the recorded sew's)
//                    { type: "failed", left, right, message }
//                    { type: "state", left, right, extra, cloth, samples, selfContactMm, wall, clothTime, speed, substeps, settling }
//                       samples holds [elapsed seconds, xyz...] per accepted substep. cloth views its last xyz.
//                    { type: "rest", left, right, extra, quiet, speed }   (the cloth is quiet at the target, or settling hit its cap)
//                    { type: "live-failed", left, right, extra, message }   (the step was refused; the session is unchanged)
//
// Live mode. Each step asks the solver for LIVE_STEP_S of cloth time with the arms moved at most LIVE_SPEED_DEG_S x
// LIVE_STEP_S (or one trunk channel at most TRUNK_SPEED_DEG_S x LIVE_STEP_S) toward the target (session.advance /
// advance_pose: the checked moving-body step), and posts the cloth as soon as that step is accepted. A new target
// replaces the old one between steps. At the target the steps continue with the form still (the cloth swings and
// settles) until every accepted substep stayed below QUIET_M_S for QUIET_STEPS consecutive still moves,
// or SETTLE_CAP steps passed. Current engines supply actual endpoint velocities; older engines use
// displacement over each returned substep, never a whole-move average that can hide a reversing swing.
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

async function sew({ body, pattern, fit, settings, left, right, recorded, previousRefusal, fabric, state }) {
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
  const began = performance.now();
  // Another cloth's state is that cloth's own sew: the pattern's hash (fabric values included) must agree too.
  const resumed = state ? await resumeFrom(wasm, state, sources, { header, data, patternText, settingsText, left, right }) : null;
  let sewn = resumed?.session;
  if (!sewn) {
    postMessage({ type: "progress", line: `placing the pieces round the arms at ${left}° and ${right}°` });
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
  }
  const seconds = (performance.now() - began) / 1000;
  // A resumed session's own summary has no fold-up and no report: those are the checkpointed sew's, recorded with it.
  const summary = resumed ? { ...resumed.summary, resumed: true } : JSON.parse(sewn.summary());
  const cloth = sewn.cloth(), triangles = sewn.cloth_triangles(), flat = sewn.cloth_pattern_mm();
  // The whole fold-up, from the flat pieces on the board to the hung jacket (empty when resumed: the page has it).
  const frames = sewn.replay();
  session?.free();
  session = sewn;
  at = [left, right];
  // Pose channels (a trunk bend, turn, side bend) only where both the engine and the form have them.
  channels = Array.isArray(summary.channels) && typeof sewn.advance_pose === "function" ? summary.channels : [];
  atExtra = channels.map(c => c.base);
  baseArm = summary.base_arm_deg ?? 35;
  lastCloth = cloth.slice();
  postMessage({ type: "sewn", left, right, seconds, resumed: !!resumed, threads, summary, cloth, triangles, flat, frames },
    [cloth.buffer, triangles.buffer, flat.buffer, frames.buffer]);
}

// The session a precomputed sew was checkpointed in (scripts/bake-pose-opening.mjs: `<state>.json` records the
// checkpoint, `<state>.state.bin.gz` holds it), when this engine and every argument the sew would take are the ones it
// was made with: WebDrapeSession.resume rebuilds the same scene and puts the cloth's state in it, and the session then
// continues exactly as the one that sewed. Anything else (an older engine, another input, a missing or altered file,
// a state the engine refuses) returns null and the garment is sewn as before.
async function resumeFrom(wasm, state, sources, { header, data, patternText, settingsText, left, right }) {
  if (!sources || typeof wasm.WebDrapeSession.resume !== "function") return null;
  let restored;
  try {
    const { metadata_sha256, ...record } = await text(state + ".json").then(JSON.parse);
    const check = record?.checkpoint;
    const { wasm: engine, ...inputs } = sources;
    if (record.schema !== "ftx-pose-opening/1" || record.wasm_interface_stamp !== wasm.wasm_interface_stamp()
      || record.left !== left || record.right !== right || JSON.stringify(record.settings) !== settingsText
      || !Array.isArray(check?.engine_sha256) || !check.engine_sha256.includes(engine)
      || Object.entries(inputs).some(([name, hash]) => check.source_sha256?.[name] !== hash)
      || !record.summary?.report?.numerical?.settled || record.summary.report.gating.length
      || !metadata_sha256 || await fingerprintBytes(new TextEncoder().encode(JSON.stringify(record))) !== metadata_sha256) return null;
    const bytes = await gunzipped(state + ".state.bin.gz");
    if (!Number.isSafeInteger(check.count) || bytes.byteLength !== check.count * 8 || await fingerprintBytes(bytes) !== check.sha256) return null;
    restored = wasm.WebDrapeSession.resume(header, data, patternText, settingsText, left, right,
      new Float64Array(bytes.buffer, bytes.byteOffset, check.count));
    const [cloth, flat, triangles] = await Promise.all([restored.cloth(), restored.cloth_pattern_mm(),
      restored.cloth_triangles()].map(fingerprintBytes));
    if (cloth !== record.cloth_sha256 || flat !== check.flat_sha256 || triangles !== check.triangles_sha256) return null;
    // Only the history belongs to the recorded sew. Use the solver's own panels, seams and pose.
    const summary = JSON.parse(restored.summary());
    for (const key of ["pieces", "seams", "channels", "arms_deg", "cloth_vertices", "cloth_triangles"]) {
      if (JSON.stringify(summary[key]) !== JSON.stringify(record.summary[key])) return null;
    }
    postMessage({ type: "progress", line: "resuming the precomputed sew (the same engine and inputs)" });
    const session = restored;
    restored = null;
    return { session, summary: { ...summary, frames: record.summary.frames, report: record.summary.report } };
  } catch (error) {
    postMessage({ type: "progress", line: `the precomputed sew could not be resumed (${String(error?.message ?? error).slice(0, 200)}); sewing it here` });
    return null;
  } finally {
    restored?.free();
  }
}

// ---- Live mode -----------------------------------------------------------------------------------------------
// 50°/s is an arm raised at an everyday pace. Measured 2026-12-01 in Node (one thread, lined wool, 35° -> 80° then
// settling): 1.5°, 3° and 5° a step took 84, 69 and 72 s in all; 2.5° keeps the updates frequent. The trunk
// (a bend, turn or side bend: the session's pose channels) moves at 40°/s.
const LIVE_STEP_S = 0.05, LIVE_SPEED_DEG_S = 50, TRUNK_SPEED_DEG_S = 40;
const QUIET_M_S = 0.004, QUIET_STEPS = 3, SETTLE_CAP = 40;
// The session's present pose (arms, then each pose channel) and cloth (solver frame), the target being walked to,
// and whether the loop runs. `channels` are the session summary's (empty with an engine or form without them).
let at = [35, 35], atExtra = [], channels = [], baseArm = 35, lastCloth = new Float32Array(0), live = null, looping = false;
// One step from `from` toward `to`, landing exactly on `to` when within a step (from + (to - from) need not equal `to`
// in floating point, and a pose that never arrives never settles).
const toward = (from, to, speed = LIVE_SPEED_DEG_S) =>
  Math.abs(to - from) <= speed * LIVE_STEP_S ? to : from + Math.sign(to - from) * speed * LIVE_STEP_S;
const yieldToMessages = () => new Promise(resolve => setTimeout(resolve, 0));
const sameList = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

// `advance` returns [elapsed seconds, xyz...] for every accepted substep. Prefer the solver's
// velocities when present; float32 replay displacements are only a fallback for staged older engines.
// An incomplete or malformed speed receipt cannot establish quietness.
function moveSpeed(samples, previous, solver) {
  const n = previous.length, stride = n + 1, count = samples.length / stride;
  if (!n || n % 3 || !Number.isInteger(count) || count < 1) return Infinity;
  if (typeof solver.last_move === "function") {
    try {
      const report = JSON.parse(solver.last_move());
      if (!report || typeof report !== "object" || Array.isArray(report)) return Infinity;
      if (Object.prototype.hasOwnProperty.call(report, "max_speed_m_s")) {
        const speeds = report.max_speed_m_s;
        if (!Array.isArray(speeds) || speeds.length !== count) return Infinity;
        let fastest = 0;
        for (const speed of speeds) {
          if (typeof speed !== "number" || !Number.isFinite(speed) || speed < 0) return Infinity;
          if (speed > fastest) fastest = speed;
        }
        return fastest;
      }
    } catch { return Infinity; }
  }
  let time = 0, speed = 0;
  for (let offset = 0; offset < samples.length; offset += stride) {
    const nextTime = samples[offset], dt = nextTime - time;
    if (!Number.isFinite(dt) || dt <= 0) return Infinity;
    const next = samples.subarray(offset + 1, offset + stride);
    for (let i = 0; i < n; i += 3) {
      const displacement = Math.hypot(next[i] - previous[i], next[i + 1] - previous[i + 1], next[i + 2] - previous[i + 2]);
      if (!Number.isFinite(displacement)) return Infinity;
      speed = Math.max(speed, displacement / dt);
    }
    previous = next;
    time = nextTime;
  }
  return speed;
}

// The next step toward the target. A channel was baked with the arms at the base angle, so the trunk and the arms
// are never both away from rest: arms that must move first wait for the trunk to come back straight, and a trunk
// pose is reached with the arms at the base angle (the target's arms are put there).
function nextPose(target, targetExtra) {
  const rest = channels.map(c => c.base);
  const trunkAway = (extra) => extra.some((v, k) => v !== rest[k]);
  const arms = trunkAway(targetExtra) ? [baseArm, baseArm] : target;
  const wantExtra = arms[0] !== at[0] || arms[1] !== at[1] ? rest : targetExtra;
  // One trunk channel at a time, those coming back to rest first: two at once (unbending while turning) sweeps
  // so much of the body in one step that the solver's swept self-contact pair budget refused it (2026-12-01).
  const moving = atExtra.map((v, k) => v !== wantExtra[k]);
  const k = moving.findIndex((m, j) => m && wantExtra[j] === rest[j]) >= 0
    ? moving.findIndex((m, j) => m && wantExtra[j] === rest[j]) : moving.indexOf(true);
  if (k >= 0) return { arms: at, extra: atExtra.map((v, j) => (j === k ? toward(v, wantExtra[j], TRUNK_SPEED_DEG_S) : v)) };
  return { arms: [toward(at[0], arms[0]), toward(at[1], arms[1])], extra: atExtra };
}

async function liveLoop() {
  if (looping) return;
  looping = true;
  let settled = 0, quietSteps = 0, clothTime = 0;
  while (session && live) {
    const { id } = live;
    const step = nextPose(live.target, live.extra);
    const next = step.arms, nextExtra = step.extra;
    const still = next[0] === at[0] && next[1] === at[1] && sameList(nextExtra, atExtra);
    settled = still ? settled + 1 : 0;
    const began = performance.now();
    let samples, selfContactMm = null;
    try {
      // Admit the held cloth once, after the exact checkpoint was restored.
      // A failed admission stops the move. Older staged engines report no protection.
      if (typeof session.ensure_motion_self_contact === "function") {
        selfContactMm = session.ensure_motion_self_contact(1);
        if (!Number.isFinite(selfContactMm) || selfContactMm <= 0) throw Error("No cloth contact on this move.");
      }
      samples = channels.length ? session.advance_pose(next[0], next[1], Float64Array.from(nextExtra), LIVE_STEP_S)
        : session.advance(next[0], next[1], LIVE_STEP_S);
    } catch (error) {
      live = null;
      postMessage({ type: "live-failed", id, left: next[0], right: next[1], extra: nextExtra, message: String(error?.message ?? error) });
      break;
    }
    const wall = (performance.now() - began) / 1000;
    const n = lastCloth.length, stride = n + 1, substeps = samples.length / stride;
    const cloth = samples.subarray(samples.length - n);
    const speed = moveSpeed(samples, lastCloth, session);
    quietSteps = still && speed < QUIET_M_S ? quietSteps + 1 : 0;
    const quiet = quietSteps >= QUIET_STEPS;
    at = next;
    atExtra = nextExtra;
    lastCloth = cloth.slice();
    clothTime += LIVE_STEP_S;
    postMessage({ type: "state", id, left: at[0], right: at[1], extra: atExtra, cloth, samples, selfContactMm,
      wall, clothTime, speed, substeps, settling: still }, [samples.buffer]);
    if (still && (quiet || settled >= SETTLE_CAP)) {
      live = null;
      postMessage({ type: "rest", id, left: at[0], right: at[1], extra: atExtra, quiet, speed, clothTime });
      break;
    }
    await yieldToMessages();
  }
  looping = false;
}

self.onmessage = ({ data }) => {
  if (data.type === "sew") {
    sew(data).catch(error => postMessage({ type: "failed", left: data.left, right: data.right, message: String(error?.message ?? error) }));
  } else if (data.type === "live") {
    if (!session) {
      postMessage({ type: "live-failed", id: data.id, left: data.left, right: data.right, message: "nothing is sewn yet" });
      return;
    }
    const extra = Array.isArray(data.extra) && data.extra.length === channels.length ? data.extra.map(Number) : atExtra;
    live = { id: data.id, target: [data.left, data.right], extra };
    liveLoop();
  } else if (data.type === "stop") {
    live = null;
  }
};
