// Headless WebGPU for the live-cloth tests: a static server over showcase/public (plus the repository's oracle
// fixtures under /fixtures/) and Chromium with WebGPU on SwiftShader, a CPU Vulkan driver, so the GPU code runs on
// a machine without a GPU. Correctness only: SwiftShader timings say nothing about a real GPU.
import { createServer } from "node:http";
import { readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const SHOWCASE = path.resolve(HERE, "../..");
export const REPO = path.resolve(SHOWCASE, "..");
const ROOTS = [
  ["/fixtures/", path.join(REPO, "tests/fixtures/oracle/")],
  ["/", path.join(SHOWCASE, "public/")],
];
const TYPES = { ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".html": "text/html",
  ".wasm": "application/wasm", ".bin": "application/octet-stream", ".gz": "application/gzip", ".ftxnedo": "application/octet-stream" };

function resolveUrl(url) {
  const clean = decodeURIComponent(new URL(url, "http://x").pathname);
  for (const [prefix, dir] of ROOTS) {
    if (clean.startsWith(prefix)) {
      const file = path.resolve(dir, "." + clean.slice(prefix.length - 1));
      if (file.startsWith(dir)) return file;
    }
  }
  return null;
}

export async function startServer() {
  const server = createServer(async (req, res) => {
    try {
      if (req.url === "/favicon.ico") { res.writeHead(204); res.end(); return; }
      if (req.url === "/__blank") {
        res.writeHead(200, { "content-type": "text/html" });
        res.end("<!doctype html><meta charset=utf-8><title>live test</title><body></body>");
        return;
      }
      const file = resolveUrl(req.url);
      if (!file || !(await stat(file)).isFile()) throw new Error("not found");
      res.writeHead(200, { "content-type": TYPES[path.extname(file)] ?? "application/octet-stream" });
      res.end(await readFile(file));
    } catch {
      res.writeHead(404);
      res.end();
    }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  return { server, base: `http://localhost:${server.address().port}` };
}

export async function launchWebGpu() {
  return chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    // LIVE_GPU=1 runs the same tests on the machine's own GPU (Chrome on macOS or Windows).
    args: process.env.LIVE_GPU === "1" ? ["--enable-gpu"]
      : ["--no-sandbox", "--disable-dev-shm-usage", "--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader",
        "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface"],
  });
}

/** A page on the local server with a WebGPU device ready; console errors are collected in `errors`. */
export async function webGpuPage(browser, base) {
  const page = await browser.newPage({ userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  const errors = [];
  page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
  page.on("pageerror", e => errors.push(String(e)));
  await page.goto(`${base}/__blank`);
  const ok = await page.evaluate(async () => !!(navigator.gpu && (await navigator.gpu.requestAdapter())));
  if (!ok) throw new Error("no WebGPU adapter in headless Chromium");
  return { page, errors };
}
