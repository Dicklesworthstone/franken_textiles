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

/** Decompress RFC 1950 ZLIB bytes using native browser `DecompressionStream("deflate")`. */
export async function inflateZlibBrowser(zlibBytes: ArrayBuffer | Uint8Array): Promise<Uint8Array> {
  if (typeof DecompressionStream === "undefined") {
    throw new Error("DecompressionStream('deflate') is unavailable in this browser");
  }
  const src = zlibBytes instanceof Uint8Array ? zlibBytes : new Uint8Array(zlibBytes);
  const ds = new DecompressionStream("deflate");
  const writer = ds.writable.getWriter();
  // Drain reader concurrently with writer so large streams never deadlock on internal backpressure.
  const writeDone = (async () => {
    await writer.write(new Uint8Array(src));
    await writer.close();
  })();
  const chunks: Uint8Array[] = [];
  let total = 0;
  const reader = ds.readable.getReader();
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    chunks.push(value);
    total += value.byteLength;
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
): Promise<{ atlas: PatternAtlas; frames: Float32Array[]; packed: Float32Array; compressedBytes: number }> {
  const buf = await response.arrayBuffer();
  const raw = await inflateZlibBrowser(buf);
  const { atlas, frames, packed } = decodeStandaloneStream(mesh, raw);
  return { atlas, frames, packed, compressedBytes: buf.byteLength };
}
