#!/usr/bin/env node
// Emit a deterministic content-addressed ftx-wasm-manifest/1 file for a staged WASM bundle dir
// and enforce the Cloudflare 25 MiB asset limit, stamp parity with crates/ftx-wasm/src/lib.rs,
// and required JS export presence.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";

const CLOUDFLARE_LIMIT = 26_214_400; // 25 MiB
const REQUIRED_EXPORTS = [
  "wasm_interface_stamp",
  "material_bench_kit",
  "material_bench_check_design",
  "material_bench_ingest",
  "nedo_determinism_digest_json",
  "fold_up_configured",
];
const WORKER_FILES = [
  "web/worker.js",
  "web/materials-worker.js",
  "web/photo-worker.js",
  "web/trace-worker.js",
  "web/knit-worker.js",
];

const [, , dirArg, flavorArg] = process.argv;
if (!dirArg || !flavorArg) {
  console.error("usage: node tools/write_wasm_manifest.mjs <PKG_DIR> <serial|threads|simd128>");
  process.exit(2);
}

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const pkgDir = resolve(dirArg);
const wasmPath = join(pkgDir, "ftx_wasm_bg.wasm");
const jsPath = join(pkgDir, "ftx_wasm.js");
const gzPath = join(pkgDir, "ftx_wasm_bg.wasm.gz");

const libRs = readFileSync(join(repoRoot, "crates/ftx-wasm/src/lib.rs"), "utf8");
const stampMatch = libRs.match(/pub const WASM_INTERFACE_STAMP: &str = "([^"]+)";/);
if (!stampMatch) {
  console.error("ERROR: WASM_INTERFACE_STAMP not found in crates/ftx-wasm/src/lib.rs");
  process.exit(1);
}
const wasmInterfaceStamp = stampMatch[1];

for (const wf of WORKER_FILES) {
  const wfPath = join(repoRoot, wf);
  if (existsSync(wfPath)) {
    const wfText = readFileSync(wfPath, "utf8");
    if (!wfText.includes(wasmInterfaceStamp)) {
      console.error(`ERROR: ${wf} does not match WASM_INTERFACE_STAMP '${wasmInterfaceStamp}'`);
      process.exit(1);
    }
  }
}

const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");

const wasmBuf = readFileSync(wasmPath);
if (wasmBuf.byteLength > CLOUDFLARE_LIMIT) {
  console.error(`ERROR: ${wasmPath} is ${wasmBuf.byteLength} bytes (> ${CLOUDFLARE_LIMIT} B Cloudflare 25 MiB limit)`);
  process.exit(1);
}
const jsBuf = readFileSync(jsPath);
const jsText = jsBuf.toString("utf8");
for (const sym of REQUIRED_EXPORTS) {
  if (!new RegExp(`^export (?:async )?function ${sym}\\(`, "m").test(jsText)) {
    console.error(`ERROR: ${jsPath} is missing required export '${sym}'`);
    process.exit(1);
  }
}
// Only the two workbench engines resume the posing room's saved sessions.
const session = jsText.match(/^export class WebDrapeSession \{([\s\S]*?)^\}/m)?.[1] ?? "";
if (flavorArg !== "simd128" && !/^ +ensure_motion_self_contact\(/m.test(session)) {
  console.error(`ERROR: ${jsPath} is missing WebDrapeSession.ensure_motion_self_contact`);
  process.exit(1);
}
const exportedSymbols = Array.from(
  new Set(Array.from(jsText.matchAll(/^export\s+(?:async\s+)?(?:function|class|const)\s+([A-Za-z0-9_$]+)/gm), (m) => m[1])),
).sort();
const exportSurfaceSha256 = sha256(Buffer.from(exportedSymbols.join("\n"), "utf8"));

let gitCommit = "unknown";
try {
  gitCommit = execFileSync("git", ["rev-parse", "HEAD"], { cwd: repoRoot, encoding: "utf8" }).trim();
} catch {
  // leave "unknown" if outside git
}

const manifest = {
  schema: "ftx-wasm-manifest/1",
  flavor: flavorArg,
  wasm_interface_stamp: wasmInterfaceStamp,
  git_commit: gitCommit,
  wasm_file: "ftx_wasm_bg.wasm",
  wasm_bytes: wasmBuf.byteLength,
  wasm_sha256: sha256(wasmBuf),
  js_file: "ftx_wasm.js",
  js_bytes: jsBuf.byteLength,
  js_sha256: sha256(jsBuf),
  export_surface_count: exportedSymbols.length,
  export_surface_sha256: exportSurfaceSha256,
  ...(existsSync(gzPath)
    ? (() => {
        const gzBuf = readFileSync(gzPath);
        if (!gunzipSync(gzBuf, { maxOutputLength: CLOUDFLARE_LIMIT }).equals(wasmBuf)) {
          throw Error(`${gzPath}: decompressed bytes differ from raw Wasm`);
        }
        return {
          wasm_gz_file: "ftx_wasm_bg.wasm.gz",
          wasm_gz_bytes: gzBuf.byteLength,
          wasm_gz_sha256: sha256(gzBuf),
        };
      })()
    : {}),
  required_exports_verified: REQUIRED_EXPORTS,
  cloudflare_25mib_cap_bytes: CLOUDFLARE_LIMIT,
};

const outPath = join(pkgDir, "manifest.json");
writeFileSync(outPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
console.log(
  `wrote ${outPath} (flavor=${flavorArg}, stamp=${wasmInterfaceStamp}, wasm=${wasmBuf.byteLength} B, sha256=${manifest.wasm_sha256.slice(0, 12)})`,
);
