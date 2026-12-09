// Stage the NeDO checkpoint for the live page: copy a converted `.ftxnedo` (tools/nedo/convert_nedo.py from the
// pinned upstream checkpoint, see tools/nedo/PIN.md) to public/live/nedo-2026-12-05.ftxnedo after checking it.
// The file is git-ignored (converted weights stay out of the repository) but served by the site.
//
//   node scripts/stage-nedo-weights.mjs [PATH]      (default: $FTX_NEDO_WEIGHTS)
//
// Upstream: https://github.com/zhojyu/nedo @ ef77a7c9, checkpoints/2026-12-05.pt, Apache-2.0.
import { chmodSync, copyFileSync, existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseFtxnedo } from "../public/live/engine/nedo-weights.mjs";

export const PINNED = {
  file: "nedo-2026-12-05.ftxnedo",
  checkpointSha256: "2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f",
  payloadSha256: "1e6d969912ff353553ab3ba1c70fde08852c9ce65ae355d7df5b08499a390e09",
  width: 96,
  depth: 1,
  paramCount: 113574,
};

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const STAGED = path.join(HERE, "../public/live", PINNED.file);

/** Throws unless `bytes` is the pinned checkpoint. */
export async function verifyPinned(bytes) {
  const { header, W, D, payloadSha256 } = await parseFtxnedo(bytes);
  const problems = [];
  if (W !== PINNED.width || D !== PINNED.depth) problems.push(`architecture W=${W} D=${D}`);
  if (header.param_count !== PINNED.paramCount) problems.push(`param_count ${header.param_count}`);
  if (payloadSha256 !== PINNED.payloadSha256) problems.push(`payload sha ${payloadSha256}`);
  if (header.upstream?.checkpoint_sha256 !== PINNED.checkpointSha256) problems.push("checkpoint sha in header");
  if (problems.length) throw new Error(`not the pinned NeDO checkpoint: ${problems.join(", ")}`);
  return header;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const ensure = process.argv.includes("--ensure");
  const positional = process.argv.slice(2).find(a => !a.startsWith("--"));
  const source = positional || process.env.FTX_NEDO_WEIGHTS;
  if (ensure && (!source || !existsSync(source))) {
    if (existsSync(STAGED)) {
      await verifyPinned(readFileSync(STAGED));
      chmodSync(STAGED, 0o644);
      console.log(`verified staged ${STAGED} (payload ${PINNED.payloadSha256})`);
      process.exit(0);
    }
    console.error(`missing ${STAGED}; set FTX_NEDO_WEIGHTS or run: node scripts/stage-nedo-weights.mjs PATH.ftxnedo`);
    process.exit(2);
  }
  if (!source || !existsSync(source)) {
    console.error("usage: node scripts/stage-nedo-weights.mjs [--ensure] [PATH.ftxnedo] (or set FTX_NEDO_WEIGHTS); convert with tools/nedo/convert_nedo.py");
    process.exit(2);
  }
  await verifyPinned(readFileSync(source));
  copyFileSync(source, STAGED);
  chmodSync(STAGED, 0o644);
  await verifyPinned(readFileSync(STAGED));
  console.log(`staged ${STAGED} (payload ${PINNED.payloadSha256})`);
}
