/**
 * Browser loader for standalone RFC 1950 ZLIB `.ftxgv` v2 Geometry Video archives.
 *
 * Scope & honesty boundary (Four Claims):
 * - Display & web-replay transport only. Decoded positions drive 3D playback only; flat-pattern
 *   dimensions, solver JSON hashes, and IPC contact audits remain on exact FP64 outputs.
 */

import {
  decodeStandaloneStream,
  type GarmentMeshDescriptor,
  type PatternAtlas,
} from "./codec";

/** Maximum permitted uncompressed `.ftxgv` payload size (64 MiB) to refuse ZLIB bombs. */
export const MAX_FTGV_RAW_BYTES = 64 * 1024 * 1024;

/** Decode disjoint sample ranges from the same integrity-checked recording.
 * The assembly window starts at sample 1. Its first two samples are keyframes. */
export async function decodeRecording(
  assembly: Response, sewn: Response, stride: number, total: number, firstSewn: number,
) {
  if (!Number.isSafeInteger(total) || !Number.isSafeInteger(firstSewn) || firstSewn < 3 || firstSewn >= total ||
      !Number.isSafeInteger(stride) || stride < 3 || stride % 3 || total * stride * 4 > MAX_FTGV_RAW_BYTES) {
    throw new Error("Mismatched garment sample ranges");
  }
  const packed = new Float32Array(total * stride);
  const [tailSource, assemblySource] = await Promise.all([
    restorePhysicalFrames(packed, sewn, stride, firstSewn),
    restorePhysicalFrames(packed.subarray(stride, firstSewn * stride), assembly, stride, 1),
  ]);
  // Equal dimensions alone cannot identify a sew. A stale assembly can
  // otherwise jump to a different garment at the first physical frame.
  if (tailSource.some((byte, i) => byte !== assemblySource[i])) {
    throw new Error("Mismatched FPZ1 recording sources");
  }
  return packed;
}

/** Restore an FPZ1 window and return its source digest. Fetch integrity covers the window bytes. */
export async function restorePhysicalFrames(
  packed: Float32Array, response: Response, stride: number, first: number,
) {
  if (!Number.isSafeInteger(stride) || stride < 3 || stride % 3 || packed.length % stride) {
    throw new Error("Mismatched FPZ1 garment stride");
  }
  const bytes = new Uint8Array(await response.arrayBuffer());
  const head = new DataView(bytes.buffer);
  const count = packed.length / stride;
  if (bytes.length < 48 || head.getUint32(0) !== 0x46505a31 || head.getUint32(4, true) !== stride ||
      head.getUint32(8, true) !== count || head.getUint32(12, true) !== first || first < 1 || first >= count) {
    throw new Error("Mismatched FPZ1 garment recording");
  }
  const words = (1 + count - first) * stride;
  const planes = await inflateZlibBrowser(bytes.subarray(48), Math.min(4 * words, MAX_FTGV_RAW_BYTES));
  if (planes.length !== 4 * words) throw new Error("Incomplete FPZ1 garment recording");
  const bits = new Uint32Array(packed.buffer, packed.byteOffset, packed.length);
  for (let i = 0; i < words; i++) {
    const zig = planes[i] | (planes[words + i] << 8) | (planes[2 * words + i] << 16) | (planes[3 * words + i] << 24);
    const at = i < stride ? i : i + (first - 1) * stride;
    const prev = i < 2 * stride ? 0 : bits[at - stride];
    bits[at] = prev + ((zig >>> 1) ^ -(zig & 1));
    if (!Number.isFinite(packed[at])) throw new Error("Invalid FPZ1 garment coordinate");
  }
  return bytes.slice(16, 48);
}

/** Decompress RFC 1950 ZLIB bytes using native browser `DecompressionStream("deflate")`. */
export async function inflateZlibBrowser(
  zlibBytes: ArrayBuffer | Uint8Array,
  maxBytes = MAX_FTGV_RAW_BYTES,
): Promise<Uint8Array> {
  if (typeof DecompressionStream === "undefined") {
    throw new Error("DecompressionStream('deflate') is unavailable in this browser");
  }
  const src = zlibBytes instanceof Uint8Array ? zlibBytes : new Uint8Array(zlibBytes);
  const ds = new DecompressionStream("deflate");
  const writer = ds.writable.getWriter();
  // Drain reader concurrently with writer so large streams never deadlock on internal backpressure.
  const writeDone = (async () => {
    try {
      await writer.write(new Uint8Array(src));
      await writer.close();
    } catch {
      // Reader cancellation (e.g. maxBytes exceeded) aborts writable; surface reader's error instead.
    }
  })();
  const chunks: Uint8Array[] = [];
  let total = 0;
  const reader = ds.readable.getReader();
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel();
      await writeDone;
      throw new Error(`Inflated .ftxgv stream exceeds limit (${maxBytes} bytes)`);
    }
    chunks.push(value);
  }
  await writeDone;
  const out = new Uint8Array(total);
  let offset = 0;
  for (const c of chunks) {
    out.set(c, offset);
    offset += c.byteLength;
  }
  return out;
}

/** Decode a ZLIB-compressed standalone `.ftxgv` v2 response into packed Float32 frames `[f0..., f1..., ...]`. */
export async function decodeFtxgvResponse(
  mesh: GarmentMeshDescriptor,
  response: Response,
  assembly?: { firstSewn: number; total: number },
): Promise<{ atlas: PatternAtlas; frames: Float32Array[]; packed: Float32Array; compressedBytes: number }> {
  const buf = await response.arrayBuffer();
  const raw = await inflateZlibBrowser(buf);
  if (assembly && (raw.length < 48 || new DataView(raw.buffer, raw.byteOffset).getUint32(12, true) !== assembly.total)) {
    throw new Error("Mismatched FTGV recording length");
  }
  const { atlas, frames, packed } = decodeStandaloneStream(mesh, raw, assembly?.firstSewn);
  return { atlas, frames, packed, compressedBytes: buf.byteLength };
}
