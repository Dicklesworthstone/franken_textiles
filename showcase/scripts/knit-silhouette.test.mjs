import assert from "node:assert/strict";
import { test } from "node:test";
import { traceSilhouette } from "../components/knit/silhouette.mjs";

function raster(width, height, predicate, foreground = 0, background = 255) {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const i = (y * width + x) * 4, value = predicate(x + 0.5, y + 0.5) ? foreground : background;
    data[i] = data[i + 1] = data[i + 2] = value;
    data[i + 3] = 255;
  }
  return { width, height, data };
}

// Independent point test used on the input design and the returned physical outline.
function contains(polygon, x, y) {
  let inside = false;
  for (let i = 0, j = polygon.length - 1; i < polygon.length; j = i++) {
    const a = polygon[i], b = polygon[j];
    if (((a[1] > y) !== (b[1] > y)) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]) inside = !inside;
  }
  return inside;
}

function independentOverlap(image, traced) {
  const { boundsPx: b, pixelSizeMm: scale } = traced.report;
  const center = (b.left + b.right) / 2;
  let intersection = 0, union = 0;
  for (let y = 0; y < image.height; y++) for (let x = 0; x < image.width; x++) {
    const source = image.data[(y * image.width + x) * 4] === 0;
    const output = contains(traced.outlineMm, (x + 0.5 - center) * scale, (b.bottom - y - 0.5) * scale);
    if (source && output) intersection++;
    if (source || output) union++;
  }
  return intersection / union;
}

test("rectangle retains exact dimensions, winding and omitted foreground", () => {
  const image = raster(64, 64, (x, y) => (x >= 16 && x < 48 && y >= 8 && y < 56) || (x >= 2 && x < 4 && y >= 2 && y < 4));
  const snapshot = image.data.slice();
  const traced = traceSilhouette(image, 300);
  assert.deepEqual(traced.outlineMm, [[-100, 0], [100, 0], [100, 300], [-100, 300]]);
  assert.equal(traced.report.widthMm, 200);
  assert.equal(traced.report.heightMm, 300);
  assert.equal(traced.report.componentPixels, 32 * 48);
  assert.equal(traced.report.ignoredPixels, 4);
  assert.equal(traced.report.overlap, 1);
  assert.deepEqual(image.data, snapshot, "tracing never mutates the source pixels");
});

test("synthetic curved and bodice silhouettes retain at least 95% independent pixel overlap", () => {
  const bodice = [[22, 8], [44, 8], [48, 24], [64, 32], [80, 24], [84, 8], [106, 8], [112, 44], [100, 58], [106, 116], [22, 116], [28, 58], [16, 44]];
  const designs = [
    raster(128, 128, (x, y) => (x - 64) ** 2 + (y - 64) ** 2 < 42 ** 2),
    raster(128, 128, (x, y) => contains(bodice, x, y)),
    raster(128, 128, (x, y) => x >= 28 + (116 - y) * 0.15 && x <= 100 - (116 - y) * 0.15 && y >= 12 && y < 116),
  ];
  for (const image of designs) {
    const traced = traceSilhouette(image, 320);
    assert.ok(independentOverlap(image, traced) >= 0.95);
    assert.ok(traced.report.overlap >= 0.95, "the reported pixel-space admission also passes");
    assert.equal(Math.min(...traced.outlineMm.map(p => p[1])), 0);
    assert.equal(Math.max(...traced.outlineMm.map(p => p[1])), 320);
    assert.ok(traced.outlineMm.length <= 1000);
    assert.deepEqual(traceSilhouette(image, 320), traced);
  }
});

test("alpha compositing matches an explicitly white-composited silhouette", () => {
  const translucent = raster(64, 64, (x, y) => x >= 12 && x < 52 && y >= 8 && y < 56);
  const composite = raster(64, 64, (x, y) => x >= 12 && x < 52 && y >= 8 && y < 56, 127);
  for (let i = 0; i < translucent.data.length; i += 4) {
    if (translucent.data[i] === 0) translucent.data[i + 3] = 128;
    else { translucent.data[i] = translucent.data[i + 1] = translucent.data[i + 2] = 0; translucent.data[i + 3] = 0; }
  }
  assert.deepEqual(traceSilhouette(translucent, 200), traceSilhouette(composite, 200));
});

test("light-foreground selection is explicit and preserves the same silhouette", () => {
  const shape = (x, y) => x >= 16 && x < 48 && y >= 8 && y < 56;
  const dark = traceSilhouette(raster(64, 64, shape), 240);
  const inverse = raster(64, 64, shape, 255, 0);
  assert.deepEqual(traceSilhouette(inverse, 240, { foreground: "light" }).outlineMm, dark.outlineMm);
  assert.throws(() => traceSilhouette(inverse, 240), /image edge/);
});

test("holes, corner pinches and clipped outlines refuse rather than changing the shape", () => {
  const ring = raster(64, 64, (x, y) => x >= 8 && x < 56 && y >= 8 && y < 56 && !(x >= 24 && x < 40 && y >= 24 && y < 40));
  assert.throws(() => traceSilhouette(ring, 300), /hole/);
  // A hole connected to the exterior only through a diagonal pixel corner has a non-simple boundary.
  const pinch = raster(16, 16, (x, y) => x >= 3 && x < 13 && y >= 3 && y < 13 && !(x >= 5 && x < 12 && y >= 5 && y < 12) && !(x >= 12 && y >= 12));
  assert.throws(() => traceSilhouette(pinch, 300), /corner|pinch/);
  assert.throws(() => traceSilhouette(raster(32, 32, (x, y) => x < 20 && y > 4 && y < 28), 300), /image edge/);
});

test("uniform, tiny and malformed images and invalid sizes refuse", () => {
  assert.throws(() => traceSilhouette(raster(32, 32, () => false), 100), /contrasting/);
  assert.throws(() => traceSilhouette(raster(32, 32, (x, y) => x > 10 && x < 12 && y > 10 && y < 12), 100), /16 pixels/);
  const good = raster(32, 32, (x, y) => x >= 8 && x < 24 && y >= 8 && y < 24);
  for (const height of [0, -1, NaN, Infinity, 2001]) assert.throws(() => traceSilhouette(good, height), /height/);
  for (const width of [0, -1, 1.5, NaN, 513]) assert.throws(() => traceSilhouette({ ...good, width }, 100), /512/);
  assert.throws(() => traceSilhouette({ ...good, data: new Uint8Array(4) }, 100), /four byte/);
  assert.throws(() => traceSilhouette(good, 100, { foreground: "auto" }), /dark or light/);
});
