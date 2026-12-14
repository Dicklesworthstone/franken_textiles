// Touch posing on /live/: a one-finger drag on the form's left forearm (real touch events through the DevTools protocol,
// on a touch-enabled phone viewport) moves the left arm, as a mouse drag does.
//   LIVE_SITE=http://localhost:PORT node --test scripts/live-touch.test.mjs
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const SITE = process.env.LIVE_SITE;
const skip = !SITE && "set LIVE_SITE to a served build";
let browser;
before(async () => {
  if (skip) return;
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--no-sandbox", "--disable-dev-shm-usage", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--enable-unsafe-webgpu",
      "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface"] });
});
after(async () => { await browser?.close(); });

test("a one-finger drag on the forearm poses the arm", { skip, timeout: 900_000 }, async () => {
  const context = await browser.newContext({ viewport: { width: 412, height: 915 }, hasTouch: true, isMobile: true, deviceScaleFactor: 2,
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(String(e)));
  await page.goto(SITE + "/live/?debug", { waitUntil: "load" });
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 300_000 });
  await page.locator(".live-figure").scrollIntoViewIfNeeded();
  await page.waitForFunction(() => window.__ftxLive?.display().draws > 0);
  const before = await page.evaluate(() => window.__ftxLive.values());
  // the forearm (the wrist itself sits under the zoom buttons at a phone's edge)
  const hand = await page.evaluate(() => window.__ftxLive.screenOf("lowerarm01.L"));
  assert.ok(hand, "forearm on screen");
  const cdp = await context.newCDPSession(page);
  const touch = (type, x, y) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] });
  await touch("touchStart", hand.x, hand.y);
  for (let k = 1; k <= 25; k++) { await touch("touchMove", hand.x + k, hand.y - 4 * k); await page.waitForTimeout(150); }
  await page.waitForFunction(start => window.__ftxLive.values().some(([name, v], i) =>
    name.startsWith("shoulderL") && Math.abs(v - start[i][1]) > .05), before, { timeout: 300_000 });
  const help = await page.textContent(".live-help");
  await touch("touchEnd", 0, 0);
  const after = await page.evaluate(() => window.__ftxLive.values());
  const moved = after.filter(([, v], k) => Math.abs(v - before[k][1]) > 0.05).map(([name]) => name);
  console.log(`while touching: "${help}"; joints moved: ${moved.join(", ")}`);
  assert.match(help, /Moving the left (forearm|upper arm|wrist)$/);
  assert.ok(moved.some(n => n.startsWith("shoulderL")), `left shoulder moved: ${moved}`);
  assert.deepEqual(errors, []);
  await context.close();
});
