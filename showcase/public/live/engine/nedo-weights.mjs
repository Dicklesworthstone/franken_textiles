// NeDO weights for the browser: parse a `.ftxnedo` file (FTXNEDO1, written by crates/ftx-drape/src/nedo/weights.rs)
// into the flat f32 parameter vector in upstream PyTorch order, and slice it into named tensors.
//
// Parameter order and shapes follow zhojyu/nedo@ef77a7c9 `nedo/nn/network.py` (Apache-2.0), as tabulated in
// docs/nedo-solver-plan.md §2.1: input encoder, `depth` mean-graph blocks, output norm, direction head, scale head.
// Linear weights are row-major (out, in), as PyTorch stores them.

const MAGIC = "FTXNEDO1";

/** Parameter count for width W and depth D: the sum of tensorTable (113,574 at W=96, D=1; 1,022 at W=8, D=1). */
export function paramCount(W, D) {
  return 3 * W * W + D * (9 * W * W + 10 * W) + 21 * W + 6;
}

/** Named tensors in canonical order: [{name, rows, cols, offset}], cols = 1 for vectors. */
export function tensorTable(W, D) {
  const t = [];
  let off = 0;
  const add = (name, rows, cols = 1) => { t.push({ name, rows, cols, offset: off }); off += rows * cols; };
  add("enc0.w", W, 9); add("enc0.b", W);
  add("enc2.w", W, W); add("enc2.b", W);
  for (let b = 0; b < D; b++) {
    add(`b${b}.n1.g`, W); add(`b${b}.n1.b`, W);
    add(`b${b}.proj.w`, W, W); add(`b${b}.proj.b`, W);
    add(`b${b}.n2.g`, W); add(`b${b}.n2.b`, W);
    add(`b${b}.mlp0.w`, 4 * W, W); add(`b${b}.mlp0.b`, 4 * W);
    add(`b${b}.mlp2.w`, W, 4 * W); add(`b${b}.mlp2.b`, W);
  }
  add("out.g", W); add("out.b", W);
  add("dir0.w", W, W); add("dir0.b", W);
  add("dir2.w", 3, W); add("dir2.b", 3);
  add("scale0.w", W, W); add("scale0.b", W);
  add("scale2.w", 3, W); add("scale2.b", 3);
  if (off !== paramCount(W, D)) throw new Error(`NeDO tensor table ${off} != ${paramCount(W, D)}`);
  return t;
}

async function inflateRaw(bytes) {
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

async function sha256Hex(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Parse a `.ftxnedo` file. Fails closed: magic, architecture, parameter count, exact payload length,
 * payload SHA-256 and finiteness of every parameter are all checked.
 * @param {ArrayBuffer|Uint8Array} buffer
 * @returns {Promise<{header: object, params: Float32Array, W: number, D: number}>}
 */
export async function parseFtxnedo(buffer) {
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  if (bytes.length < 16 || new TextDecoder().decode(bytes.subarray(0, 8)) !== MAGIC) {
    throw new Error("not a .ftxnedo file (magic)");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const headerLength = Number(view.getBigUint64(8, true));
  if (headerLength > 65536 || 16 + headerLength > bytes.length) throw new Error(".ftxnedo header length out of range");
  const header = JSON.parse(new TextDecoder().decode(bytes.subarray(16, 16 + headerLength)));
  const W = header.width, D = header.depth;
  if (header.architecture !== "learned_optimizer_v1" || header.input_dim !== 9 || !(W >= 4 && W <= 512) || !(D >= 1 && D <= 8)) {
    throw new Error(".ftxnedo architecture not supported");
  }
  if (header.param_count !== paramCount(W, D)) throw new Error(".ftxnedo parameter count mismatch");
  const payload = bytes.subarray(16 + headerLength);
  const raw = header.compression === "deflate" ? await inflateRaw(payload)
    : header.compression === "none" ? payload.slice() : null;
  if (!raw) throw new Error(`.ftxnedo compression ${header.compression} not supported`);
  if (raw.length !== 4 * header.param_count) throw new Error(".ftxnedo payload length mismatch");
  const sha = await sha256Hex(raw);
  if (sha !== header.payload_sha256) throw new Error(".ftxnedo payload SHA-256 mismatch");
  const params = new Float32Array(raw.buffer, raw.byteOffset, header.param_count).slice();
  for (let i = 0; i < params.length; i++) if (!Number.isFinite(params[i])) throw new Error(`.ftxnedo parameter ${i} not finite`);
  return { header, params, W, D, payloadSha256: sha };
}
