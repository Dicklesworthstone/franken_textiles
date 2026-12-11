#!/usr/bin/env node
// E2E + negative-control verification for tools/write_wasm_manifest.mjs and
// showcase/scripts/check-deploy.sh (ftx-1kf7).
const assert = require("node:assert/strict");
const { execFile, execFileSync, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

function runScriptAsync(cmd, args) {
  return new Promise((resolve) => {
    execFile(cmd, args, { encoding: "utf8" }, (err, stdout, stderr) => {
      resolve({ status: err ? (typeof err.code === "number" ? err.code : 1) : 0, stdout, stderr });
    });
  });
}

const repoRoot = path.resolve(__dirname, "..");
const libRs = fs.readFileSync(path.join(repoRoot, "crates/ftx-wasm/src/lib.rs"), "utf8");
const stampMatch = libRs.match(/pub const WASM_INTERFACE_STAMP: &str = "([^"]+)";/);
assert.ok(stampMatch, "WASM_INTERFACE_STAMP missing in crates/ftx-wasm/src/lib.rs");
const EXPECTED_STAMP = stampMatch[1];
const EXPECTED_REV = EXPECTED_STAMP.split("/")[1];

const GOOD_JS = [
  "export function wasm_interface_stamp() { return '" + EXPECTED_STAMP + "'; }",
  "export function material_bench_kit() {}",
  "export function material_bench_check_design() {}",
  "export function material_bench_ingest() {}",
  "export function nedo_determinism_digest_json() {}",
  "export function fold_up_configured() {}",
].join("\n");

test("write_wasm_manifest.mjs writes valid ftx-wasm-manifest/1 and refuses missing exports or >25 MiB wasm", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ftx_wasm_manifest_test_"));
  const wasmBytes = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  fs.writeFileSync(path.join(tmp, "ftx_wasm_bg.wasm"), wasmBytes);
  fs.writeFileSync(path.join(tmp, "ftx_wasm.js"), GOOD_JS);

  execFileSync("node", [path.join(repoRoot, "tools/write_wasm_manifest.mjs"), tmp, "serial"], {
    stdio: "pipe",
  });
  const m = JSON.parse(fs.readFileSync(path.join(tmp, "manifest.json"), "utf8"));
  assert.equal(m.schema, "ftx-wasm-manifest/1");
  assert.equal(m.flavor, "serial");
  assert.equal(m.wasm_interface_stamp, EXPECTED_STAMP);
  assert.equal(m.wasm_bytes, wasmBytes.byteLength);
  assert.match(m.wasm_sha256, /^[0-9a-f]{64}$/);
  assert.match(m.js_sha256, /^[0-9a-f]{64}$/);

  // Negative control 1: missing required export must refuse.
  const badExportDir = fs.mkdtempSync(path.join(os.tmpdir(), "ftx_wasm_manifest_badexp_"));
  fs.writeFileSync(path.join(badExportDir, "ftx_wasm_bg.wasm"), wasmBytes);
  fs.writeFileSync(path.join(badExportDir, "ftx_wasm.js"), "export function wasm_interface_stamp() {}");
  const badExp = spawnSync("node", [path.join(repoRoot, "tools/write_wasm_manifest.mjs"), badExportDir, "serial"]);
  assert.notEqual(badExp.status, 0, "missing material_bench_kit export must refuse");

  // Negative control 2: > 25 MiB wasm binary must refuse.
  const bigDir = fs.mkdtempSync(path.join(os.tmpdir(), "ftx_wasm_manifest_big_"));
  fs.writeFileSync(path.join(bigDir, "ftx_wasm_bg.wasm"), Buffer.alloc(26_214_401));
  fs.writeFileSync(path.join(bigDir, "ftx_wasm.js"), GOOD_JS);
  const badSize = spawnSync("node", [path.join(repoRoot, "tools/write_wasm_manifest.mjs"), bigDir, "serial"]);
  assert.notEqual(badSize.status, 0, ">25 MiB wasm must refuse");
});

function startMockSite(opts = {}) {
  const {
    manifestStamp = EXPECTED_STAMP,
    manifestCache = "public, no-cache, no-transform",
    workerStamp = EXPECTED_STAMP,
    workerRev = EXPECTED_REV,
    jsBody = GOOD_JS,
  } = opts;
  const server = http.createServer((req, res) => {
    const url = req.url || "/";
    if (url === "/no-such-page/") {
      res.writeHead(404);
      return res.end("not found");
    }
    if (url === "/media/bolero.mp4" && req.headers.range) {
      res.writeHead(206, { "Content-Range": "bytes 0-99/1000", "Content-Type": "video/mp4" });
      return res.end(Buffer.alloc(100));
    }
    if (url.endsWith("/ftx_wasm_bg.wasm")) {
      const headers = { "Content-Type": "application/wasm", "Cache-Control": "public, no-cache, no-transform" };
      if (url.includes("pkg-threads")) headers["Cross-Origin-Embedder-Policy"] = "require-corp";
      res.writeHead(200, headers);
      return res.end(Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]));
    }
    if (url.endsWith("/manifest.json") && (url.includes("/pkg/") || url.includes("/pkg-threads/") || url.includes("/wasm/"))) {
      const flavor = url.includes("pkg-threads") ? "threads" : url.includes("/wasm/") ? "simd128" : "serial";
      res.writeHead(200, { "Content-Type": "application/json", "Cache-Control": manifestCache });
      return res.end(
        JSON.stringify({
          schema: "ftx-wasm-manifest/1",
          flavor,
          wasm_interface_stamp: manifestStamp,
          wasm_bytes: 123456,
          wasm_sha256: "a".repeat(64),
          js_sha256: "b".repeat(64),
        }),
      );
    }
    if (url === "/workbench/pkg/ftx_wasm.js") {
      res.writeHead(200, { "Content-Type": "application/javascript" });
      return res.end(jsBody);
    }
    if (url === "/workbench/pkg-threads/ftx_wasm.js" || url === "/labs/pose-worker.mjs") {
      res.writeHead(200, {
        "Content-Type": "application/javascript",
        "Cross-Origin-Embedder-Policy": "require-corp",
      });
      return res.end("export {};");
    }
    if (url.startsWith("/workbench/") && url.endsWith("worker.js")) {
      res.writeHead(200, {
        "Content-Type": "application/javascript",
        "Cache-Control": "public, max-age=0, must-revalidate, no-transform",
      });
      return res.end(`const STAMP="${workerStamp}"; import("./pkg/ftx_wasm.js?v=${workerRev}");`);
    }
    if (url.startsWith("/_next/static/chunks/")) {
      res.writeHead(200, { "Content-Type": "application/javascript", "Cache-Control": "public, max-age=31536000, immutable" });
      return res.end("// chunk");
    }
    const baseHeaders = {
      "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy": "default-src 'self' data: blob:",
      "Cache-Control": "public, max-age=0, must-revalidate, no-transform",
    };
    if (url === "/studies/pose/") {
      baseHeaders["Cross-Origin-Opener-Policy"] = "same-origin";
      baseHeaders["Cross-Origin-Embedder-Policy"] = "require-corp";
    }
    const addr = server.address();
    const origin = `http://127.0.0.1:${addr.port}`;
    res.writeHead(200, baseHeaders);
    res.end(`<!doctype html><link rel="canonical" href="${origin}/"><script src="/_next/static/chunks/app-123.js"></script>`);
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      resolve({ server, url: `http://127.0.0.1:${port}` });
    });
  });
}

test("check-deploy.sh passes on valid mock site and fails closed on stale stamp, missing export, or missing no-cache", async () => {
  const script = path.join(repoRoot, "showcase/scripts/check-deploy.sh");

  // Positive control.
  {
    const { server, url } = await startMockSite();
    try {
      const r = await runScriptAsync("sh", [script, url]);
      assert.equal(r.status, 0, `check-deploy.sh failed on valid mock:\n${r.stdout}\n${r.stderr}`);
    } finally {
      server.closeAllConnections?.();
      server.close();
    }
  }

  // Negative control 1: stale manifest stamp.
  {
    const { server, url } = await startMockSite({ manifestStamp: "ftx-wasm-interface/2026-11-30.1" });
    try {
      const r = await runScriptAsync("sh", [script, url]);
      assert.notEqual(r.status, 0, "stale manifest stamp must fail check-deploy.sh");
      assert.match(r.stdout, /FAIL .*manifest\.json/);
    } finally {
      server.closeAllConnections?.();
      server.close();
    }
  }

  // Negative control 2: missing material_bench_kit export in JS glue.
  {
    const { server, url } = await startMockSite({ jsBody: "export function wasm_interface_stamp() {}" });
    try {
      const r = await runScriptAsync("sh", [script, url]);
      assert.notEqual(r.status, 0, "missing material_bench_kit export must fail check-deploy.sh");
      assert.match(r.stdout, /FAIL .*missing export material_bench_kit/);
    } finally {
      server.closeAllConnections?.();
      server.close();
    }
  }

  // Negative control 3: manifest missing no-cache header.
  {
    const { server, url } = await startMockSite({ manifestCache: "public, max-age=3600" });
    try {
      const r = await runScriptAsync("sh", [script, url]);
      assert.notEqual(r.status, 0, "manifest without no-cache must fail check-deploy.sh");
      assert.match(r.stdout, /FAIL .*no-cache missing/);
    } finally {
      server.closeAllConnections?.();
      server.close();
    }
  }

  // Negative control 4: stale worker stamp (2026-11-30.1) fails naming the worker.
  {
    const { server, url } = await startMockSite({
      workerStamp: "ftx-wasm-interface/2026-11-30.1",
      workerRev: "2026-11-30.1",
    });
    try {
      const r = await runScriptAsync("sh", [script, url]);
      assert.notEqual(r.status, 0, "stale worker stamp must fail check-deploy.sh");
      assert.match(r.stdout, /FAIL .*\/workbench\/materials-worker\.js stamp mismatch/);
    } finally {
      server.closeAllConnections?.();
      server.close();
    }
  }
});
