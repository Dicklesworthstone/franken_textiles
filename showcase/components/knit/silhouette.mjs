/**
 * Local raster silhouettes for the knitting outline drafter.
 * Coordinates leave this boundary in millimetres, x right and y up, with the hem at zero.
 * The overlap is pixel-centre IoU at the analysed resolution, not knitted-shape fidelity.
 */
export const MAX_TRACE_DIMENSION = 512;
const MAX_POINTS = 1000;
const MAX_CORNERS = 8192;
const MAX_SIMPLIFY_WORK = 2_000_000;

/** @typedef {[number, number]} Point */
/** @typedef {{width: number, height: number, data: Uint8Array | Uint8ClampedArray}} Raster */

/** @param {Uint32Array} histogram */
function otsu(histogram) {
  const total = histogram.reduce((sum, n) => sum + n, 0);
  let sum = 0;
  for (let i = 0; i < 256; i++) sum += i * histogram[i];
  let count = 0, partial = 0, best = -1, first = 0, last = 0;
  for (let i = 0; i < 255; i++) {
    count += histogram[i];
    partial += i * histogram[i];
    if (!count || count === total) continue;
    const delta = partial / count - (sum - partial) / (total - count);
    const score = count * (total - count) * delta * delta;
    if (score > best) { best = score; first = i; last = i; }
    else if (score === best) last = i;
  }
  if (best <= 0) throw new Error("The image has no contrasting silhouette. Use a solid shape on a contrasting background.");
  return Math.floor((first + last) / 2);
}

/** @param {Point[]} points @param {number} epsilon */
function simplifyBoundary(points, epsilon) {
  if (!epsilon) return points;
  // Preserve all four extrema, so the chosen physical height and aspect ratio survive simplification.
  const anchors = new Set([0]);
  for (const [axis, sign] of [[0, 1], [0, -1], [1, 1], [1, -1]]) {
    let at = 0;
    for (let i = 1; i < points.length; i++) if (sign * points[i][axis] > sign * points[at][axis]) at = i;
    anchors.add(at);
  }
  const stops = [...anchors].sort((a, b) => a - b);
  stops.push(points.length);
  const loop = [...points, points[0]];
  const keep = new Uint8Array(loop.length);
  let work = 0;
  for (let a = 1; a < stops.length; a++) {
    const stack = [[stops[a - 1], stops[a]]];
    keep[stops[a - 1]] = keep[stops[a]] = 1;
    while (stack.length) {
      const [lo, hi] = stack.pop();
      const [x, y] = loop[lo], dx = loop[hi][0] - x, dy = loop[hi][1] - y;
      const length2 = dx * dx + dy * dy;
      let worst = epsilon * epsilon, at = -1;
      for (let i = lo + 1; i < hi; i++) {
        if (++work > MAX_SIMPLIFY_WORK) throw new Error("The silhouette is too intricate to simplify within the work limit. Use a simpler image.");
        const px = loop[i][0] - x, py = loop[i][1] - y;
        const t = length2 ? Math.max(0, Math.min(1, (px * dx + py * dy) / length2)) : 0;
        const distance2 = (px - t * dx) ** 2 + (py - t * dy) ** 2;
        if (distance2 > worst) { worst = distance2; at = i; }
      }
      if (at >= 0) { keep[at] = 1; stack.push([lo, at], [at, hi]); }
    }
  }
  return points.filter((_, i) => keep[i]);
}

/** @param {Point[]} points */
function isSimple(points) {
  /** @param {Point} a @param {Point} b @param {Point} c */
  const cross = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
  /** @param {Point} a @param {Point} b @param {Point} c */
  const on = (a, b, c) => cross(a, b, c) === 0 && c[0] >= Math.min(a[0], b[0]) && c[0] <= Math.max(a[0], b[0]) && c[1] >= Math.min(a[1], b[1]) && c[1] <= Math.max(a[1], b[1]);
  for (let i = 0; i < points.length; i++) {
    const a = points[i], b = points[(i + 1) % points.length];
    for (let j = i + 2; j < points.length; j++) {
      if (i === 0 && j === points.length - 1) continue;
      const c = points[j], d = points[(j + 1) % points.length];
      const abC = cross(a, b, c), abD = cross(a, b, d), cdA = cross(c, d, a), cdB = cross(c, d, b);
      if ((abC * abD < 0 && cdA * cdB < 0)
        || on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)) return false;
    }
  }
  return true;
}

/** @param {Point[]} points @param {Int32Array} labels @param {number} selected @param {number} width @param {number} height */
function pixelOverlap(points, labels, selected, width, height) {
  let intersection = 0, union = 0;
  for (let y = 0; y < height; y++) {
    const line = y + 0.5, crossings = [];
    for (let i = 0; i < points.length; i++) {
      const a = points[i], b = points[(i + 1) % points.length];
      if ((a[1] <= line) !== (b[1] <= line)) crossings.push(a[0] + (line - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
    }
    crossings.sort((a, b) => a - b);
    let crossing = 0;
    for (let x = 0; x < width; x++) {
      while (crossing < crossings.length && crossings[crossing] <= x + 0.5) crossing++;
      const inside = crossing % 2 === 1, foreground = labels[y * width + x] === selected;
      if (inside && foreground) intersection++;
      if (inside || foreground) union++;
    }
  }
  return intersection / union;
}

/**
 * Thresholds the raster, retains its largest four-connected foreground component and traces its boundary.
 * A clipped, holed or pinched component refuses. Removed components and simplification error are reported.
 * @param {Raster} raster At most 512 by 512 pixels. Alpha is composited over white.
 * @param {number} heightMm Explicit finished height, greater than zero and at most 2000 mm.
 * @param {{foreground?: "dark" | "light"}} [options]
 */
export function traceSilhouette(raster, heightMm, options = {}) {
  const { width, height, data } = raster;
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1
    || width > MAX_TRACE_DIMENSION || height > MAX_TRACE_DIMENSION) {
    throw new Error("Analyse an image no larger than 512 by 512 pixels.");
  }
  if (!(data instanceof Uint8Array || data instanceof Uint8ClampedArray) || data.length !== width * height * 4) {
    throw new Error("The raster must contain exactly four byte channels per pixel.");
  }
  if (!Number.isFinite(heightMm) || heightMm <= 0 || heightMm > 2000) throw new Error("Choose a silhouette height greater than zero and no more than 2000 mm.");
  const foreground = options.foreground ?? "dark";
  if (foreground !== "dark" && foreground !== "light") throw new Error("Choose a dark or light foreground.");
  const size = width * height, gray = new Uint8Array(size), histogram = new Uint32Array(256);
  for (let i = 0; i < size; i++) {
    const p = i * 4, alpha = data[p + 3];
    const luminance = (77 * data[p] + 150 * data[p + 1] + 29 * data[p + 2] + 128) >>> 8;
    const value = Math.floor((luminance * alpha + 255 * (255 - alpha) + 127) / 255);
    gray[i] = value;
    histogram[value]++;
  }
  const threshold = otsu(histogram);
  const labels = new Int32Array(size), queue = new Int32Array(size);
  let component = 0, selected = 0, componentPixels = 0, foregroundPixels = 0;
  const isForeground = (i) => foreground === "dark" ? gray[i] <= threshold : gray[i] > threshold;
  for (let start = 0; start < size; start++) {
    if (labels[start] || !isForeground(start)) continue;
    component++;
    labels[start] = component;
    queue[0] = start;
    let read = 0, count = 1;
    while (read < count) {
      const at = queue[read++], x = at % width, y = Math.floor(at / width);
      for (const next of [x ? at - 1 : -1, x + 1 < width ? at + 1 : -1, y ? at - width : -1, y + 1 < height ? at + width : -1]) {
        if (next >= 0 && !labels[next] && isForeground(next)) { labels[next] = component; queue[count++] = next; }
      }
    }
    foregroundPixels += count;
    // Equal-sized components retain raster order deterministically; the omitted pixels stay visible in the report.
    if (count > componentPixels) { componentPixels = count; selected = component; }
  }
  if (componentPixels < 16) throw new Error("The largest silhouette has fewer than 16 pixels. Use a larger, solid shape.");

  const stride = width + 1, edges = new Int32Array(stride * (height + 1));
  edges.fill(-1);
  let edgeCount = 0, start = edges.length, left = width, top = height, right = 0, bottom = 0;
  const edge = (a, b) => {
    if (edges[a] !== -1) throw new Error("The silhouette touches itself at a corner. Thicken or separate that pinch before tracing.");
    edges[a] = b;
    edgeCount++;
    start = Math.min(start, a);
  };
  for (let i = 0; i < size; i++) {
    if (labels[i] !== selected) continue;
    const x = i % width, y = Math.floor(i / width), a = y * stride + x;
    if (!x || !y || x === width - 1 || y === height - 1) throw new Error("The silhouette reaches the image edge. Leave a clear margin so its whole outline is visible.");
    left = Math.min(left, x); right = Math.max(right, x + 1);
    top = Math.min(top, y); bottom = Math.max(bottom, y + 1);
    if (labels[i - width] !== selected) edge(a, a + 1);
    if (labels[i + 1] !== selected) edge(a + 1, a + 1 + stride);
    if (labels[i + width] !== selected) edge(a + 1 + stride, a + stride);
    if (labels[i - 1] !== selected) edge(a + stride, a);
  }
  /** @type {Point[]} */
  const corners = [];
  let cursor = start, previousDirection = 0, walked = 0;
  do {
    const next = edges[cursor], direction = next - cursor;
    if (next < 0 || walked >= edgeCount) throw new Error("The silhouette boundary could not be followed as one closed outline.");
    if (direction !== previousDirection) corners.push([cursor % stride, Math.floor(cursor / stride)]);
    if (corners.length > MAX_CORNERS) throw new Error("The silhouette has too many corners. Use a simpler or smaller image.");
    previousDirection = direction;
    cursor = next;
    walked++;
  } while (cursor !== start);
  if (walked !== edgeCount) throw new Error("The silhouette contains a hole. The flat outline drafter needs one filled shape without enclosed holes.");

  let chosen = null, overlap = 0, simplificationPixels = 0;
  for (const epsilon of [0.75, 0.25, 0]) {
    const points = simplifyBoundary(corners, epsilon);
    if (points.length > MAX_POINTS || points.length < 3 || !isSimple(points)) continue;
    const shared = pixelOverlap(points, labels, selected, width, height);
    if (shared >= 0.95) { chosen = points; overlap = shared; simplificationPixels = epsilon; break; }
  }
  if (!chosen) throw new Error("The silhouette cannot retain 95% pixel overlap within 1000 outline points. Use a simpler image.");
  const scale = heightMm / (bottom - top), center = (left + right) / 2;
  /** @type {Point[]} */
  const outlineMm = chosen.map(([x, y]) => /** @type {Point} */ ([(x - center) * scale, (bottom - y) * scale])).reverse();
  return {
    outlineMm,
    report: {
      threshold, foreground, foregroundPixels, componentPixels, ignoredPixels: foregroundPixels - componentPixels,
      vertices: outlineMm.length, widthMm: (right - left) * scale, heightMm, overlap, simplificationPixels,
      pixelSizeMm: scale, boundsPx: { left, top, right, bottom }, sourceWidthPx: width, sourceHeightPx: height,
    },
  };
}
