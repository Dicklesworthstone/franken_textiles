// The live figure's engine: a posable form (rig.mjs, ik.mjs), its collision surface skinned on the GPU
// (body-gpu.mjs), and a production garment solved on the GPU every frame (cloth-gpu.mjs): by vertex block descent by
// default, or by the NeDO learned optimizer (nedo-net.mjs, `solver: "nedo"`, needs the weights).
// Positions come back to the page through a small ring of staging buffers, read asynchronously, so the page draws
// the cloth one or two frames behind the GPU and never waits on it.
//
// Inputs are the files that showcase/scripts/bake-live-garment.mjs writes for one garment: the rigged form
// (`ftx-posable-body/1` header with `rig`, and its arrays) and the garment (`ftx-live-garment/1` from
// WebDrapeSession.live_export, plus display topology).

import { ClothSim } from "./cloth-gpu.mjs";
import { BodyCollider } from "./body-gpu.mjs";
import { parseFtxnedo } from "./nedo-weights.mjs";
import { parseRig, forwardKinematics, packTransforms } from "./rig.mjs";
import { Poser } from "./ik.mjs";

/** Typed views of an `ftx-live-garment/1` export (header JSON + little-endian blob). */
export function garmentModel(header, blob) {
  const bytes = blob.byteOffset % 4 === 0 ? blob : blob.slice();
  const arr = (name, Type) => {
    const a = header.arrays[name];
    if (!a) return null;
    return new Type(bytes.buffer, bytes.byteOffset + a.offset, a.count);
  };
  const f = name => arr(name, Float32Array);
  const u = name => arr(name, Uint32Array);
  const n = header.counts?.vertices ?? f("x").length / 3;
  return {
    n,
    x: f("x"), v: f("v"), mass: f("mass"),
    tris: u("tri_v"), triArea: f("tri_area"), triG: f("tri_g"), triMat: u("tri_material"),
    materials: header.materials,
    hinges: u("hinge_v"), hingeK: f("hinge_k"), hingeWeight: f("hinge_weight"),
    hingeBending: f("hinge_bending"), bending: header.bending,
    // the production models (serde snake_case): axis_aligned | principal, quadratic | discrete_shells
    compressionModel: header.compression_model ?? "axis_aligned", bendingModel: header.bending_model ?? "quadratic",
    hingeRest: f("hinge_rest_angle"), hingeDihedralWeight: f("hinge_dihedral_weight"), hingeOrient: f("hinge_orient"),
    elastics: u("elastic_v"), elasticRest: f("elastic_rest"), elasticEa: f("elastic_ea"),
    weld: u("weld"),
  };
}

/** Is WebGPU usable here with the limits the engine needs? Resolves to an adapter or null. */
export async function webGpuAdapter() {
  if (typeof navigator === "undefined" || !navigator.gpu) return null;
  try {
    const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
    if (!adapter) return null;
    const l = adapter.limits;
    if (l.maxStorageBuffersPerShaderStage < 8 || l.maxComputeWorkgroupStorageSize < 16384 || l.maxComputeInvocationsPerWorkgroup < 256) return null;
    return adapter;
  } catch {
    return null;
  }
}

// Velocity damping rate (1/s), either solver: air drag and the fabric's internal friction. The production solver's
// implicit steps of 1/20 s dissipate a swinging cloth within a few steps; at 1/300 s the live steps hardly do, and the
// undamped cloth kept flapping after the form stopped (the bolero's front panel still moved 95 mm in the second after
// an arm raise, production 6 mm). 10/s settles like production (docs/live-cloth-plan.md, "Checked against production").
const DAMPING = 10;

export class LiveEngine {
  /**
   * @param {GPUAdapter} adapter
   * @param {{weights?: ArrayBuffer, body: {header: object, bin: Uint8Array}, garment: {header: object, bin: Uint8Array},
   *   solver?: "vbd"|"nedo", dt?: number, iterations?: number, polish?: number, measure?: boolean, substeps?: number,
   *   selfContact?: object|false|null}} o
   *   solver: vertex block descent by default; NeDO (weights required) when asked for, guarded and polished by
   *   `polish` block-descent sweeps (cloth-gpu.mjs). Both solve the same incremental potential: the same damping,
   *   friction and cloth-cloth contact.
   */
  static async create(adapter, o) {
    const device = await adapter.requestDevice({ label: "ftx-live" });
    try {
      const engine = new LiveEngine(device, o, o.weights ? await parseFtxnedo(o.weights) : null);
      await engine.ready;
      return engine;
    } catch (error) {
      device.destroy();  // a figure that could not start holds no GPU memory
      throw error;
    }
  }

  constructor(device, o, weights) {
    this.device = device;
    this.destroyed = false;
    this.lost = false;
    device.lost.then(info => { this.lost = info; });
    this.rig = parseRig(o.body.header, o.body.bin);
    this.poser = new Poser(this.rig, { maxSpeed: o.maxSpeed ?? 1 });
    this.model = garmentModel(o.garment.header, o.garment.bin);
    const contact = o.garment.header.contact ?? {};
    this.dt = o.dt ?? 1 / 300;
    this.substeps = o.substeps ?? 5;
    this.solver = o.solver ?? "vbd";
    // Smoothed lagged friction treats slip below ε_v·h per step as sticking, so a resting garment can creep at up to
    // about ε_v: the production session's ε_v (1 mm/s for these garments). NeDO used to keep the 1 cm/s it was trained
    // with (upstream friction_eps 0.01), and a held garment crept at up to that speed.
    const frictionEpsV = o.frictionEpsV ?? contact.friction_eps_v_m_s ?? 0.01;
    const selfContact = o.selfContact === false || o.selfContact === null
      ? null
      : { penaltyRadius: 3e-3, penaltyStiffness: 20000, ...o.selfContact };
    this.sim = new ClothSim(device, this.model, {
      solver: this.solver, dt: this.dt, iterations: o.iterations, polish: o.polish, measure: o.measure, maxStep: o.maxStep, coarse: o.coarse,
      damping: o.damping ?? DAMPING,
      gravity: o.garment.header.gravity ?? [0, 0, -9.81],
      contact: { radius: o.contactRadius ?? Math.max(2e-3, contact.body_offset_m ?? 0), stiffness: o.contactStiffness ?? 20000,  // stiffness experiment (docs/live-cloth-plan.md): 1000 N/m let a rising arm push 3 mm in, 5000 kept +0.07 mm, 20000 +1.39 mm
        friction: contact.friction ?? 0.4, eps: frictionEpsV * this.dt },
      nedo: weights ? { W: weights.W, D: weights.D, params: weights.params, eps: weights.header.layer_norm_eps, initialScale: weights.header.initial_scale } : undefined,
      // Cloth-cloth contact (self-gpu.mjs), at the production session's own cloth thickness where it simulates self
      // contact (else 1 mm), on by default for both solvers (`selfContact: false` turns it off) as penalty planes
      // inside the solve, 3 mm and 20,000 N/m (the body contact's stiffness): with them the bolero's arms up to 90° and
      // down again ended with no cloth edge through the cloth (10 without), 7 mm RMS from production. Cutting the
      // solved step back with DAT as well (`truncate: true`) tore triangles and left more crossings (43); NeDO without
      // any cloth-cloth contact passed cloth through cloth (docs/live-cloth-plan.md, Measurements).
      selfContact: selfContact ? { thickness: contact.self?.thickness_m ?? 1e-3, ...selfContact } : null,
    });
    const col = this.rig.surfaces.collision;
    // the collision surface's own rows (the extra source rows only feed derived vertices)
    const rows = col.vertices;
    const rest = col.rest.subarray(0, 3 * rows);
    let lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    for (let i = 0; i < col.base.length; i += 3) for (let a = 0; a < 3; a++) { lo[a] = Math.min(lo[a], col.base[i + a]); hi[a] = Math.max(hi[a], col.base[i + a]); }
    // room for raised arms: the reach of the arms around the shoulders
    const reach = 0.45;
    lo = lo.map((v, a) => v - (a === 2 ? 0.05 : reach));
    hi = hi.map((v, a) => v + reach);
    this.collider = new BodyCollider(device, {
      rest, tris: col.tris, bones: col.bones.subarray(0, rows * col.k), weights: col.weights.subarray(0, rows * col.k),
      k: col.k, boneCount: this.rig.bones.length,
    }, { cell: 0.03, margin: 0.02, bounds: { lo, hi } });
    this.collider.attach(this.sim);
    this.ring = Array.from({ length: 3 }, () => ({
      buffer: device.createBuffer({ size: this.model.n * 16, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST }), busy: false,
    }));
    this.latest = { positions: Float32Array.from(this.model.x), frame: -1, time: 0 };
    this.frame = 0;
    this.clothTime = 0;
    this.inFlight = 0;  // frames submitted and not yet finished on the GPU
    this.ready = Promise.all([this.sim.ready, this.collider.ready]);
  }

  /** Bone transforms of the current pose (for drawing the form with the same skin). */
  transforms() { return forwardKinematics(this.rig, this.poser.deltas()).transforms; }

  /** Can a frame be submitted now? At most two frames run on the GPU at once, so a slow GPU never builds a backlog. */
  canStep() { return !this.destroyed && !this.lost && this.inFlight < 2; }

  /**
   * Let the exported drape come to rest on this engine's contact model before anyone sees it: `frames` frames at the
   * current pose with the velocity cleared after every substep, so the cloth creeps onto the form (held by friction)
   * instead of falling and sliding, then `freeFrames` ordinary frames so it also finds its rest with momentum (the
   * trousers, hung from their waistband, sagged 4 mm in the first 0.4 s after the creeping part alone, then stopped).
   * The production drape rests partly on body-vertex-against-cloth-face contacts that the live model (cloth vertices
   * and edge midpoints against the body) does not have, so it settles a few millimetres.
   * Resolves with the settled positions when the GPU is done; the figure's cloth time (`clothTime`) does not advance.
   */
  async settle(frames = 30, freeFrames = 40) {
    const { device, sim } = this;
    const S = this.substeps;
    for (let f = 0; f < frames + freeFrames; f++) {
      if (this.destroyed || this.lost) return this.latest.positions;
      this.collider.setPose(packTransforms(this.transforms()), S);
      const enc = device.createCommandEncoder({ label: `live settle ${f}` });
      this.collider.encodeFrame(enc);
      for (let s = 0; s < S; s++) {
        const pass = enc.beginComputePass();
        sim.encodeSubstep(pass, s);
        pass.end();
        if (f < frames) enc.clearBuffer(sim.v);
      }
      device.queue.submit([enc.finish()]);
      if (f % 5 === 4) {
        await device.queue.onSubmittedWorkDone();  // keep the queue short on a slow GPU
        if (this.destroyed || this.lost) return this.latest.positions;
      }
    }
    await device.queue.onSubmittedWorkDone();
    if (this.destroyed || this.lost) return this.latest.positions;
    const x = await sim.readPositions();
    if (this.destroyed || this.lost) return this.latest.positions;
    this.latest = { positions: x, frame: -1, time: 0 };
    return x;
  }

  /**
   * Advance one display frame: the form moves from its last pose to the poser's current one over `substeps`
   * substeps of `dt`. Returns false (and does nothing) while two frames are still running; otherwise submits and
   * returns true at once. Positions arrive in `latest` when the GPU is done.
   */
  step() {
    if (!this.canStep()) return false;
    const { device } = this;
    const S = this.substeps;
    this.collider.setPose(packTransforms(this.transforms()), S);
    const enc = device.createCommandEncoder({ label: `live frame ${this.frame}` });
    this.collider.encodeFrame(enc);
    const pass = enc.beginComputePass();
    for (let s = 0; s < S; s++) this.sim.encodeSubstep(pass, s);
    this.sim.encodePasses(pass, this.sim.passes.diag);
    pass.end();
    const slot = this.ring.find(r => !r.busy);
    const frame = this.frame++;
    this.clothTime += S * this.dt;
    if (slot) enc.copyBufferToBuffer(this.sim.x, 0, slot.buffer, 0, this.model.n * 16);
    device.queue.submit([enc.finish()]);
    this.inFlight++;
    device.queue.onSubmittedWorkDone().then(() => { this.inFlight--; }, () => { this.inFlight--; });
    if (!slot) return true; // every staging buffer is still in flight: skip this frame's readback
    slot.busy = true;
    const time = this.clothTime;
    slot.buffer.mapAsync(GPUMapMode.READ).then(() => {
      if (this.destroyed) { try { slot.buffer.unmap(); } catch {} slot.busy = false; return; }
      const raw = new Float32Array(slot.buffer.getMappedRange());
      if (frame > this.latest.frame) {
        const out = this.latest.frame < 0 ? new Float32Array(3 * this.model.n) : this.latest.positions;
        for (let i = 0; i < this.model.n; i++) { out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2]; }
        this.latest = { positions: out, frame, time };
      }
      slot.buffer.unmap();
      slot.busy = false;
    }, () => { slot.busy = false; });
    return true;
  }

  /** Telemetry: contact clearance, speed, NeDO state (reads back; call a few times a second at most). */
  diagnostics() { return this.sim.diagnostics(); }

  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    for (const r of this.ring) r.buffer.destroy();
    this.collider.destroy();
    this.sim.destroy();
    this.device.destroy();
  }
}
