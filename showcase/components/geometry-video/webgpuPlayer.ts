/**
 * Hardware-accelerated WebCodecs `VideoDecoder` + WebGPU `3W×H` Luma-Packed Geometry Video Player.
 *
 * Pipeline (zero CPU vertex streaming, zero normal stream):
 * 1. A single `3W × H` grayscale luma texture stores `[X | Y | Z]` side-by-side (100% immune to
 *    YUV 4:2:0 chroma subsampling).
 * 2. Hardware-decoded `VideoFrame`s from `VideoDecoder` (10-bit AV1 / HEVC produced by
 *    `ftx viewer SIMDIR --export-y4m`) upload straight to GPU memory via
 *    `device.queue.copyExternalImageToTexture` (< 0.2 ms, zero CPU readback), OR live decoded
 *    `.ftxgv` frames upload via `device.queue.writeTexture` into the same `rgba16float` texture.
 * 3. The WGSL vertex shader runs `textureLoad` (WGSL equivalent of `texelFetch`) clamped strictly
 *    inside each vertex's own sewing-panel tile and computes smooth normals live via 4-neighbor
 *    finite differences `normalize(cross(P(u+1,v)-P(u-1,v), P(u,v+1)-P(u,v-1)))`.
 *
 * Four-Claims honesty boundary:
 * - Strictly display & GPU web-replay transport; never authoritative for measurements or contact.
 */

import type { BBox3, GarmentMeshDescriptor, PatternAtlas } from "./codec";

/** WGSL vertex + fragment shader: `textureLoad` on `3W×H` luma atlas + 4-neighbor live normals. */
export const LUMA_3W_WGSL = /* wgsl */ `
struct Uniforms {
  mvp: mat4x4<f32>,
  bbox_min: vec4<f32>,   // .xyz = min (m), .w = atlas_width
  bbox_span: vec4<f32>,  // .xyz = span (m), .w = atlas_height
  light_dir: vec4<f32>,  // .xyz = key light (Z-up world)
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var uLumaTex: texture_2d<f32>;

struct VertexIn {
  @location(0) atlas_uv: vec2<f32>,     // (vertU - 0.5, vertV - 0.5)
  @location(1) tile_bounds: vec4<f32>,  // (x0, y0, x0 + w - 1, y0 + h - 1)
  @location(2) color: vec3<f32>,
};

struct VertexOut {
  @builtin(position) clip_pos: vec4<f32>,
  @location(0) world_normal: vec3<f32>,
  @location(1) base_color: vec3<f32>,
};

fn fetch_channel(x: i32, y: i32, channel_idx: i32, atlas_w: i32) -> f32 {
  return textureLoad(uLumaTex, vec2<i32>(channel_idx * atlas_w + x, y), 0).r;
}

fn sample_panel_pos(u_in: f32, v_in: f32, bounds: vec4<f32>) -> vec3<f32> {
  let atlas_w = i32(u.bbox_min.w + 0.5);
  let fx = clamp(u_in, bounds.x, bounds.z);
  let fy = clamp(v_in, bounds.y, bounds.w);
  let x0 = i32(floor(fx));
  let y0 = i32(floor(fy));
  let x1 = min(i32(bounds.z + 0.5), x0 + 1);
  let y1 = min(i32(bounds.w + 0.5), y0 + 1);
  let tx = fx - f32(x0);
  let ty = fy - f32(y0);
  let w00 = (1.0 - tx) * (1.0 - ty);
  let w10 = tx * (1.0 - ty);
  let w01 = (1.0 - tx) * ty;
  let w11 = tx * ty;

  var norm_pos = vec3<f32>(0.0, 0.0, 0.0);
  for (var c: i32 = 0; c < 3; c = c + 1) {
    let v00 = fetch_channel(x0, y0, c, atlas_w);
    let v10 = fetch_channel(x1, y0, c, atlas_w);
    let v01 = fetch_channel(x0, y1, c, atlas_w);
    let v11 = fetch_channel(x1, y1, c, atlas_w);
    norm_pos[c] = w00 * v00 + w10 * v10 + w01 * v01 + w11 * v11;
  }
  return u.bbox_min.xyz + norm_pos * u.bbox_span.xyz;
}

@vertex
fn vs_main(vin: VertexIn) -> VertexOut {
  let p = sample_panel_pos(vin.atlas_uv.x, vin.atlas_uv.y, vin.tile_bounds);
  // Live 4-neighbor finite-difference normal strictly inside owning panel tile (0 B normal stream).
  let p_r = sample_panel_pos(vin.atlas_uv.x + 1.0, vin.atlas_uv.y, vin.tile_bounds);
  let p_l = sample_panel_pos(vin.atlas_uv.x - 1.0, vin.atlas_uv.y, vin.tile_bounds);
  let p_u = sample_panel_pos(vin.atlas_uv.x, vin.atlas_uv.y + 1.0, vin.tile_bounds);
  let p_d = sample_panel_pos(vin.atlas_uv.x, vin.atlas_uv.y - 1.0, vin.tile_bounds);
  let dp_du = p_r - p_l;
  let dp_dv = p_u - p_d;
  let raw_n = cross(dp_du, dp_dv);
  let n_len = length(raw_n);
  let nrm = select(vec3<f32>(0.0, -1.0, 0.0), raw_n / n_len, n_len > 1e-7);

  var out: VertexOut;
  out.clip_pos = u.mvp * vec4<f32>(p, 1.0);
  out.world_normal = nrm;
  out.base_color = vin.color;
  return out;
}

@fragment
fn fs_main(fin: VertexOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
  let n = normalize(select(-fin.world_normal, fin.world_normal, is_front));
  let l_key = normalize(u.light_dir.xyz);
  let l_rim = normalize(vec3<f32>(-0.7, 0.5, 0.5));
  let ndl = max(dot(n, l_key), 0.0);
  let rim = max(dot(n, l_rim), 0.0) * 0.28;
  let hemi = 0.24 + 0.16 * (n.z * 0.5 + 0.5);
  let shade = hemi + 0.78 * ndl + rim;
  let col = clamp(fin.base_color * shade, vec3<f32>(0.0), vec3<f32>(1.0));
  return vec4<f32>(col, 1.0);
}
`;

const _f32Scratch = new Float32Array(1);
const _u32Scratch = new Uint32Array(_f32Scratch.buffer);

/** Convert IEEE-754 float32 in `[0, 1]` to IEEE-754 binary16 (uint16) for `rgba16float` upload. */
export function f32ToF16(val: number): number {
  if (!Number.isFinite(val) || val <= 0) return 0;
  const clamped = Math.min(1, val);
  _f32Scratch[0] = clamped;
  const bits = _u32Scratch[0];
  const sign = (bits >>> 16) & 0x8000;
  const exp = ((bits >>> 23) & 0xff) - 127 + 15;
  let frac = (bits >>> 13) & 0x03ff;
  if (exp <= 0) {
    if (exp < -10) return sign;
    frac = ((bits & 0x007fffff) | 0x00800000) >>> (14 - exp);
    return sign | frac;
  }
  if (exp >= 31) return sign | 0x7c00;
  return sign | (exp << 10) | frac;
}

/**
 * Pack a W×H normalized RGB atlas (`atlasRgb`, length `W * H * 3`) into an `rgba16float`
 * `3W × H` luma-packed upload buffer (`Uint16Array`, 4 half-floats per texel `[L, L, L, 1.0]`).
 */
export function packAtlasRgbToLuma3wF16(
  atlasRgb: Float32Array,
  width: number,
  height: number,
  reuse?: Uint16Array,
): Uint16Array {
  const w3 = width * 3;
  const needed = w3 * height * 4;
  const out = reuse && reuse.length === needed ? reuse : new Uint16Array(needed);
  const oneHalf = 0x3c00; // 1.0 in binary16
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const s = (y * width + x) * 3;
      for (let c = 0; c < 3; c++) {
        const h = f32ToF16(atlasRgb[s + c]);
        const d = (y * w3 + c * width + x) * 4;
        out[d] = h;
        out[d + 1] = h;
        out[d + 2] = h;
        out[d + 3] = oneHalf;
      }
    }
  }
  return out;
}

/**
 * Pure-CPU reference implementation of the exact WGSL `sample_panel_pos` + 4-neighbor finite-difference
 * normal calculation, used by Node unit tests to verify WGSL normal accuracy against analytical meshes.
 */
export function evaluateLuma3wShaderCpu(
  atlas: PatternAtlas,
  luma3w10Bit: Uint16Array,
  bbox: BBox3,
): { positions: Float32Array; normals: Float32Array } {
  const { width, vertices, panels, vertU, vertV, vertPanel } = atlas;
  const w3 = width * 3;
  const span = [bbox.max[0] - bbox.min[0], bbox.max[1] - bbox.min[1], bbox.max[2] - bbox.min[2]];

  const samplePos = (uIn: number, vIn: number, x0b: number, y0b: number, x1b: number, y1b: number): [number, number, number] => {
    const fx = Math.max(x0b, Math.min(x1b, uIn));
    const fy = Math.max(y0b, Math.min(y1b, vIn));
    const x0 = Math.floor(fx), y0 = Math.floor(fy);
    const x1 = Math.min(x1b, x0 + 1), y1 = Math.min(y1b, y0 + 1);
    const tx = fx - x0, ty = fy - y0;
    const w00 = (1 - tx) * (1 - ty), w10 = tx * (1 - ty), w01 = (1 - tx) * ty, w11 = tx * ty;
    const out: [number, number, number] = [0, 0, 0];
    for (let c = 0; c < 3; c++) {
      const ox = c * width;
      const v00 = luma3w10Bit[y0 * w3 + ox + x0] / 1023;
      const v10 = luma3w10Bit[y0 * w3 + ox + x1] / 1023;
      const v01 = luma3w10Bit[y1 * w3 + ox + x0] / 1023;
      const v11 = luma3w10Bit[y1 * w3 + ox + x1] / 1023;
      out[c] = bbox.min[c] + (w00 * v00 + w10 * v10 + w01 * v01 + w11 * v11) * span[c];
    }
    return out;
  };

  const positions = new Float32Array(vertices * 3);
  const normals = new Float32Array(vertices * 3);
  for (let v = 0; v < vertices; v++) {
    const p = panels[vertPanel[v]];
    const x0b = p.x0, y0b = p.y0, x1b = p.x0 + p.w - 1, y1b = p.y0 + p.h - 1;
    const uu = vertU[v] - 0.5, vv = vertV[v] - 0.5;
    const pc = samplePos(uu, vv, x0b, y0b, x1b, y1b);
    const pr = samplePos(uu + 1, vv, x0b, y0b, x1b, y1b);
    const pl = samplePos(uu - 1, vv, x0b, y0b, x1b, y1b);
    const pu = samplePos(uu, vv + 1, x0b, y0b, x1b, y1b);
    const pd = samplePos(uu, vv - 1, x0b, y0b, x1b, y1b);
    const dux = pr[0] - pl[0], duy = pr[1] - pl[1], duz = pr[2] - pl[2];
    const dvx = pu[0] - pd[0], dvy = pu[1] - pd[1], dvz = pu[2] - pd[2];
    const nx = duy * dvz - duz * dvy;
    const ny = duz * dvx - dux * dvz;
    const nz = dux * dvy - duy * dvx;
    const len = Math.hypot(nx, ny, nz);
    positions[v * 3] = pc[0];
    positions[v * 3 + 1] = pc[1];
    positions[v * 3 + 2] = pc[2];
    if (len > 1e-7) {
      normals[v * 3] = nx / len;
      normals[v * 3 + 1] = ny / len;
      normals[v * 3 + 2] = nz / len;
    } else {
      normals[v * 3] = 0;
      normals[v * 3 + 1] = -1;
      normals[v * 3 + 2] = 0;
    }
  }
  return { positions, normals };
}

// Minimal column-major 4×4 matrix helpers (zero external deps for WebGPU uniform math).
function mat4Perspective(fovRad: number, aspect: number, near: number, far: number): Float32Array {
  const f = 1 / Math.tan(fovRad / 2);
  const out = new Float32Array(16);
  out[0] = f / Math.max(0.01, aspect);
  out[5] = f;
  out[10] = far / (near - far);
  out[11] = -1;
  out[14] = (far * near) / (near - far);
  return out;
}

function mat4LookAt(eye: [number, number, number], target: [number, number, number], up: [number, number, number]): Float32Array {
  let zx = eye[0] - target[0], zy = eye[1] - target[1], zz = eye[2] - target[2];
  const zl = Math.hypot(zx, zy, zz) || 1;
  zx /= zl; zy /= zl; zz /= zl;
  let xx = up[1] * zz - up[2] * zy, xy = up[2] * zx - up[0] * zz, xz = up[0] * zy - up[1] * zx;
  const xl = Math.hypot(xx, xy, xz) || 1;
  xx /= xl; xy /= xl; xz /= xl;
  const yx = zy * xz - zz * xy, yy = zz * xx - zx * xz, yz = zx * xy - zy * xx;
  const out = new Float32Array(16);
  out[0] = xx; out[1] = yx; out[2] = zx; out[3] = 0;
  out[4] = xy; out[5] = yy; out[6] = zy; out[7] = 0;
  out[8] = xz; out[9] = yz; out[10] = zz; out[11] = 0;
  out[12] = -(xx * eye[0] + xy * eye[1] + xz * eye[2]);
  out[13] = -(yx * eye[0] + yy * eye[1] + yz * eye[2]);
  out[14] = -(zx * eye[0] + zy * eye[1] + zz * eye[2]);
  out[15] = 1;
  return out;
}

function mat4Mul(a: Float32Array, b: Float32Array): Float32Array {
  const out = new Float32Array(16);
  for (let col = 0; col < 4; col++) {
    for (let row = 0; row < 4; row++) {
      out[col * 4 + row] =
        a[0 * 4 + row] * b[col * 4 + 0] +
        a[1 * 4 + row] * b[col * 4 + 1] +
        a[2 * 4 + row] * b[col * 4 + 2] +
        a[3 * 4 + row] * b[col * 4 + 3];
    }
  }
  return out;
}

const PANEL_TINTS: [number, number, number][] = [
  [0.26, 0.46, 0.61],
  [0.68, 0.36, 0.27],
  [0.33, 0.55, 0.44],
  [0.62, 0.50, 0.30],
  [0.47, 0.40, 0.58],
  [0.31, 0.53, 0.58],
  [0.62, 0.41, 0.47],
];

// Minimal WebGPU type aliases so showcase compiles cleanly without @webgpu/types installed.
interface GpuLikeDevice {
  createShaderModule(desc: { code: string }): unknown;
  createBuffer(desc: { size: number; usage: number; mappedAtCreation?: boolean }): {
    getMappedRange(): ArrayBuffer;
    unmap(): void;
    destroy(): void;
  };
  createTexture(desc: { size: [number, number]; format: string; usage: number }): {
    createView(): unknown;
    destroy(): void;
  };
  createRenderPipeline(desc: unknown): { getBindGroupLayout(i: number): unknown };
  createBindGroup(desc: unknown): unknown;
  createCommandEncoder(): {
    beginRenderPass(desc: unknown): {
      setPipeline(p: unknown): void;
      setBindGroup(i: number, bg: unknown): void;
      setVertexBuffer(i: number, b: unknown): void;
      setIndexBuffer(b: unknown, fmt: string): void;
      drawIndexed(count: number): void;
      end(): void;
    };
    finish(): unknown;
  };
  queue: {
    writeBuffer(buf: unknown, off: number, data: ArrayBufferView): void;
    writeTexture(dst: unknown, data: ArrayBufferView, layout: unknown, size: [number, number]): void;
    copyExternalImageToTexture(src: { source: unknown }, dst: { texture: unknown }, size: [number, number]): void;
    submit(cmds: unknown[]): void;
  };
  destroy(): void;
}

export interface WebGpuLuma3wPlayer {
  readonly backend: "webgpu";
  readonly videoWidth: number;
  readonly videoHeight: number;
  /** Upload a live normalized W×H RGB atlas as `3W×H` `rgba16float` luma & render one frame. */
  uploadAtlasRgbAndRender(atlasRgb: Float32Array, yaw: number, pitch: number, zoom: number): number;
  /** Zero-CPU-copy WebCodecs `VideoFrame` GPU upload via `copyExternalImageToTexture` + render. */
  uploadVideoFrameAndRender(frame: VideoFrame, yaw: number, pitch: number, zoom: number): number;
  /** Re-render current GPU luma texture with updated orbit camera angles. */
  render(yaw: number, pitch: number, zoom: number): void;
  resize(width: number, height: number): void;
  dispose(): void;
}

/**
 * Initialize a WebGPU `3W×H` Geometry Video player on `canvas`.
 * Returns `null` cleanly if WebGPU is unavailable on this browser/adapter.
 */
export async function createWebGpuLuma3wPlayer(
  canvas: HTMLCanvasElement,
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  bbox: BBox3,
): Promise<WebGpuLuma3wPlayer | null> {
  const nav = navigator as Navigator & { gpu?: { requestAdapter(): Promise<{ requestDevice(): Promise<GpuLikeDevice> } | null>; getPreferredCanvasFormat(): string } };
  if (!nav.gpu) return null;
  const adapter = await nav.gpu.requestAdapter();
  if (!adapter) return null;
  const device = await adapter.requestDevice();
  const ctx = canvas.getContext("webgpu") as { configure(desc: unknown): void; getCurrentTexture(): { createView(): unknown } } | null;
  if (!ctx) {
    device.destroy();
    return null;
  }

  const format = nav.gpu.getPreferredCanvasFormat();
  ctx.configure({ device, format, alphaMode: "premultiplied" });

  const videoWidth = atlas.width * 3;
  const videoHeight = atlas.height;
  const GPUBufferUsageVertex = 0x0020;
  const GPUBufferUsageIndex = 0x0010;
  const GPUBufferUsageUniform = 0x0040;
  const GPUBufferUsageCopyDst = 0x0008;
  const GPUTextureUsageTextureBinding = 0x0004;
  const GPUTextureUsageCopyDst = 0x0002;
  const GPUTextureUsageRenderAttachment = 0x0010;

  // Static per-vertex buffer uploaded ONCE (9 floats = 36 bytes per vertex).
  const vertData = new Float32Array(atlas.vertices * 9);
  for (let v = 0; v < atlas.vertices; v++) {
    const pi = atlas.vertPanel[v];
    const p = atlas.panels[pi];
    const [r, g, b] = PANEL_TINTS[pi % PANEL_TINTS.length];
    const o = v * 9;
    vertData[o] = atlas.vertU[v] - 0.5;
    vertData[o + 1] = atlas.vertV[v] - 0.5;
    vertData[o + 2] = p.x0;
    vertData[o + 3] = p.y0;
    vertData[o + 4] = p.x0 + p.w - 1;
    vertData[o + 5] = p.y0 + p.h - 1;
    vertData[o + 6] = r;
    vertData[o + 7] = g;
    vertData[o + 8] = b;
  }

  const vertexBuffer = device.createBuffer({
    size: vertData.byteLength,
    usage: GPUBufferUsageVertex | GPUBufferUsageCopyDst,
    mappedAtCreation: true,
  });
  new Float32Array(vertexBuffer.getMappedRange()).set(vertData);
  vertexBuffer.unmap();

  const indices = Uint32Array.from(mesh.triangles);
  const indexBuffer = device.createBuffer({
    size: Math.ceil(indices.byteLength / 4) * 4,
    usage: GPUBufferUsageIndex | GPUBufferUsageCopyDst,
    mappedAtCreation: true,
  });
  new Uint32Array(indexBuffer.getMappedRange()).set(indices);
  indexBuffer.unmap();

  const uniformBuffer = device.createBuffer({
    size: 112, // mat4 (64B) + 3 * vec4 (48B)
    usage: GPUBufferUsageUniform | GPUBufferUsageCopyDst,
  });

  const lumaTexture = device.createTexture({
    size: [videoWidth, videoHeight],
    format: "rgba16float",
    usage: GPUTextureUsageTextureBinding | GPUTextureUsageCopyDst | GPUTextureUsageRenderAttachment,
  });

  let depthWidth = Math.max(1, canvas.width);
  let depthHeight = Math.max(1, canvas.height);
  let depthTexture = device.createTexture({
    size: [depthWidth, depthHeight],
    format: "depth24plus",
    usage: GPUTextureUsageRenderAttachment,
  });

  const shader = device.createShaderModule({ code: LUMA_3W_WGSL });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: {
      module: shader,
      entryPoint: "vs_main",
      buffers: [
        {
          arrayStride: 36,
          attributes: [
            { shaderLocation: 0, offset: 0, format: "float32x2" },
            { shaderLocation: 1, offset: 8, format: "float32x4" },
            { shaderLocation: 2, offset: 24, format: "float32x3" },
          ],
        },
      ],
    },
    fragment: {
      module: shader,
      entryPoint: "fs_main",
      targets: [{ format }],
    },
    primitive: { topology: "triangle-list", cullMode: "none" },
    depthStencil: { format: "depth24plus", depthWriteEnabled: true, depthCompare: "less" },
  });

  const bindGroup = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [
      { binding: 0, resource: { buffer: uniformBuffer } },
      { binding: 1, resource: lumaTexture.createView() },
    ],
  });

  const cx = 0.5 * (bbox.min[0] + bbox.max[0]);
  const cy = 0.5 * (bbox.min[1] + bbox.max[1]);
  const cz = 0.5 * (bbox.min[2] + bbox.max[2]);
  const span = [bbox.max[0] - bbox.min[0], bbox.max[1] - bbox.min[1], bbox.max[2] - bbox.min[2]];
  const radius = Math.max(span[0], span[1], span[2], 0.1);
  const uniformScratch = new Float32Array(28);
  const lumaF16Scratch = new Uint16Array(videoWidth * videoHeight * 4);

  const render = (yaw: number, pitch: number, zoom: number) => {
    const dist = (radius * 1.85) / Math.max(0.3, zoom);
    const cp = Math.cos(pitch), sp = Math.sin(pitch);
    const eye: [number, number, number] = [
      cx + dist * cp * Math.sin(yaw),
      cy - dist * cp * Math.cos(yaw),
      cz + dist * sp,
    ];
    const view = mat4LookAt(eye, [cx, cy, cz], [0, 0, 1]);
    const proj = mat4Perspective((36 * Math.PI) / 180, canvas.width / Math.max(1, canvas.height), 0.01, 20);
    const mvp = mat4Mul(proj, view);
    uniformScratch.set(mvp, 0);
    uniformScratch[16] = bbox.min[0]; uniformScratch[17] = bbox.min[1]; uniformScratch[18] = bbox.min[2]; uniformScratch[19] = atlas.width;
    uniformScratch[20] = span[0]; uniformScratch[21] = span[1]; uniformScratch[22] = span[2]; uniformScratch[23] = atlas.height;
    uniformScratch[24] = 0.55; uniformScratch[25] = -0.65; uniformScratch[26] = 0.52; uniformScratch[27] = 0;
    device.queue.writeBuffer(uniformBuffer, 0, uniformScratch);

    const enc = device.createCommandEncoder();
    const pass = enc.beginRenderPass({
      colorAttachments: [
        {
          view: ctx.getCurrentTexture().createView(),
          loadOp: "clear",
          storeOp: "store",
          clearValue: { r: 0.09, g: 0.13, b: 0.16, a: 1 },
        },
      ],
      depthStencilAttachment: {
        view: depthTexture.createView(),
        depthLoadOp: "clear",
        depthStoreOp: "store",
        depthClearValue: 1.0,
      },
    });
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, bindGroup);
    pass.setVertexBuffer(0, vertexBuffer);
    pass.setIndexBuffer(indexBuffer, "uint32");
    pass.drawIndexed(indices.length);
    pass.end();
    device.queue.submit([enc.finish()]);
  };

  return {
    backend: "webgpu",
    videoWidth,
    videoHeight,
    uploadAtlasRgbAndRender(atlasRgb, yaw, pitch, zoom) {
      const t0 = performance.now();
      const f16 = packAtlasRgbToLuma3wF16(atlasRgb, atlas.width, atlas.height, lumaF16Scratch);
      device.queue.writeTexture(
        { texture: lumaTexture },
        f16,
        { bytesPerRow: videoWidth * 8, rowsPerImage: videoHeight },
        [videoWidth, videoHeight],
      );
      render(yaw, pitch, zoom);
      return performance.now() - t0;
    },
    uploadVideoFrameAndRender(frame, yaw, pitch, zoom) {
      const t0 = performance.now();
      device.queue.copyExternalImageToTexture(
        { source: frame },
        { texture: lumaTexture },
        [videoWidth, videoHeight],
      );
      render(yaw, pitch, zoom);
      return performance.now() - t0;
    },
    render,
    resize(width, height) {
      const w = Math.max(1, Math.floor(width));
      const h = Math.max(1, Math.floor(height));
      if (w === depthWidth && h === depthHeight) return;
      canvas.width = w;
      canvas.height = h;
      depthWidth = w;
      depthHeight = h;
      depthTexture.destroy();
      depthTexture = device.createTexture({
        size: [w, h],
        format: "depth24plus",
        usage: GPUTextureUsageRenderAttachment,
      });
    },
    dispose() {
      vertexBuffer.destroy();
      indexBuffer.destroy();
      uniformBuffer.destroy();
      lumaTexture.destroy();
      depthTexture.destroy();
      device.destroy();
    },
  };
}

/**
 * WebCodecs `VideoDecoder` bridge for hardware-decoded 10-bit AV1 / HEVC `3W×H` Geometry Videos
 * (produced by `ftx viewer SIMDIR --export-y4m` + `ffmpeg`). Drops each decoded `VideoFrame`
 * directly into the WebGPU player via `copyExternalImageToTexture` and immediately closes the frame.
 */
export function createWebCodecsLuma3wDecoder(
  player: WebGpuLuma3wPlayer,
  codecString: string,
  getCamera: () => { yaw: number; pitch: number; zoom: number },
  onError?: (err: unknown) => void,
): { decodeChunk(chunk: EncodedVideoChunk): void; flush(): Promise<void>; close(): void } | null {
  if (typeof VideoDecoder === "undefined") return null;
  const decoder = new VideoDecoder({
    output(frame) {
      try {
        const cam = getCamera();
        player.uploadVideoFrameAndRender(frame, cam.yaw, cam.pitch, cam.zoom);
      } finally {
        frame.close();
      }
    },
    error(err) {
      onError?.(err);
    },
  });
  decoder.configure({
    codec: codecString,
    codedWidth: player.videoWidth,
    codedHeight: player.videoHeight,
    hardwareAcceleration: "prefer-hardware",
  });
  return {
    decodeChunk(chunk) {
      decoder.decode(chunk);
    },
    async flush() {
      await decoder.flush();
    },
    close() {
      if (decoder.state !== "closed") decoder.close();
    },
  };
}
