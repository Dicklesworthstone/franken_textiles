// Precomputes genuine `ftx-drape::knit::drape_knit_doc` solver drapes on the pinned Anny 0.6.1 92 cm
// public-prior child using the staged ftx-wasm engine (`knit_outline_json`, `knit_body_json`, `knit_drape_json`).
// Every frame written is an accepted solver state; nothing is hand-authored or smoothed.
//
//   bun scripts/bake-knit-drape.ts            (from showcase/)
//
// Writes:
//   public/exhibits/knit/drape-child.json     (manifest, solver receipts, timings, drape gating flags)
//   public/exhibits/knit/drape-child.bin.gz   (body mesh + delta-quantized 0.05 mm garment frames)
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import { applyMeasures, bodiceFromTape, outlineRequest, presetOf } from "../components/knit/shapes";

const here = new URL("..", import.meta.url);
const root = new URL("..", here);
const pkg = new URL("public/workbench/pkg/", here);
const modelPath = process.env.FTX_ANNY_MODEL || "/home/ubuntu/.cache/franken_textiles/anny-0.6.1-default.ftxbody";

const wasmBytes = readFileSync(new URL("ftx_wasm_bg.wasm", pkg));
const ftx = await import(new URL("ftx_wasm.js", pkg).href);
await ftx.default({ module_or_path: wasmBytes });
const modelBytes = new Uint8Array(readFileSync(modelPath));
const modelSha256 = createHash("sha256").update(modelBytes).digest("hex");

type Env = { ok: true; result: any } | { ok: false; refusal: { code: string; message: string } };
const call = (fn: (...args: any[]) => string, ...args: any[]): Env => JSON.parse(fn(...args));
const must = (label: string, env: Env) => {
  if (!env.ok) throw new Error(`${label} refused: ${env.refusal.code}: ${env.refusal.message}`);
  return env.result;
};

const measurementsJson = readFileSync(new URL("public/exhibits/poses/chest-520.json", here), "utf8");
const materialJson = readFileSync(new URL("tests/fixtures/materials/synthetic-coupled-knit.json", root), "utf8");
const fitData = JSON.parse(readFileSync(new URL("public/exhibits/fit/fit.json", here), "utf8")) as {
  chart: Record<string, { value_mm: number }>;
};
const tape = Object.fromEntries(Object.entries(fitData.chart).map(([k, v]) => [k, v.value_mm]));

// Chunky worsted gauge (12 wales × 16 courses per 100 mm) keeps the stitch-centre continuum mesh
// crisp (~1,000–1,400 stitches) so coupled knit draping settles cleanly in seconds while preserving
// every authored stitch loop.
const DRAPE_GAUGE = {
  wales_per_100mm: 12,
  courses_per_100mm: 16,
  needle_pitch_mm: 4.0,
  yarn_tex: 360,
  thickness_mm: 2.2,
  relaxed_after_wash: true,
};

// 1. Child's sweater front panel (same Shape Studio scoop preset sized from the 92 cm child's tape).
const scoop = presetOf("scoop");
const scoopHandles = applyMeasures(scoop, bodiceFromTape(tape)).handles;
const scoopOutline = scoop.outline(scoopHandles);
const scoopReq = outlineRequest(scoopOutline, 4, "child_92cm_sweater_front", DRAPE_GAUGE, "merino-chunky");
scoopReq.machine = "hand-knit";
scoopReq.panel.wearer_age_class = "infant_under3";
const panelDraft = must("sweater-front outline", call(ftx.knit_outline_json, JSON.stringify(scoopReq)));
console.log(
  `drafted sweater-front: ${panelDraft.stitch_count} stitches, overlap ${(panelDraft.fidelity.area_overlap * 100).toFixed(1)}%`,
);

// 2. Body-sized ribbed beanie for the 92 cm child's 480 mm head (closed half-gauge tube, free gravity drape).
const beanieInput = {
  garment: "beanie",
  machine: "hand-knit",
  gauge: DRAPE_GAUGE,
  use_priors: true,
  design: {
    name: "child_92cm_beanie",
    wearer_age_class: "infant_under3",
    head_ease_mm: 12.0,
    body_height_mm: 92.0,
    crown_depth_mm: 84.0,
    brim_rib_courses: 4,
    rib_kind: "rib_1x1",
    cam_setting: 7.0,
    yarn_id: "merino-chunky",
    carrier_id: "1",
  },
};
const beanieDraft = must(
  "child-beanie body draft",
  call(
    ftx.knit_body_json,
    JSON.stringify({
      input_json: JSON.stringify(beanieInput),
      measurements_json: measurementsJson,
    }),
    new Uint8Array(0),
  ),
);
console.log(`drafted child-beanie: ${beanieDraft.stitch_count ?? JSON.parse(beanieDraft.pattern_json).stitches.length} stitches`);

function classifyVertices(patternJson: string, stitchIds: number[]) {
  const doc = JSON.parse(patternJson) as {
    stitches: { id: number; course: number; wale: number; bed: string; kind: string; yarn_id: string }[];
    metadata: Record<string, string>;
  };
  const byId = new Map(doc.stitches.map(s => [s.id, s]));
  const held = new Set((doc.metadata.held_neck_stitch_ids ?? "").split(",").filter(Boolean).map(Number));
  let courseMin = Infinity;
  for (const s of doc.stitches) if (s.course < courseMin) courseMin = s.course;
  const primaryYarn = byId.get(stitchIds[0])?.yarn_id;
  const kinds = new Uint8Array(stitchIds.length);
  const contrast = new Uint8Array(stitchIds.length);
  for (let i = 0; i < stitchIds.length; i++) {
    const s = byId.get(stitchIds[i])!;
    kinds[i] = held.has(s.id)
      ? 5
      : s.kind === "bind_off"
        ? 6
        : s.kind === "decrease"
          ? 2
          : s.kind === "cast_on"
            ? s.course === courseMin
              ? 3
              : 4
            : s.kind === "increase" || s.kind === "split"
              ? 4
              : s.bed === "back"
                ? 1
                : 0;
    contrast[i] = primaryYarn && s.yarn_id !== primaryYarn ? 1 : 0;
  }
  return { kinds, contrast };
}

const QUANTUM_MM = 0.05;
const ARM_DEG = 35.0;

const specs = [
  {
    id: "sweater-front",
    label: "Sweater front panel",
    summary:
      "Shape Studio’s scoop-neck sweater front sized to the 92 cm child (12×16 chunky gauge, 4-course rib hem), supported at its two top shoulder corners and draped with coupled knit stretch, curl and body contact.",
    patternJson: panelDraft.pattern_json as string,
    settings: { sew_steps: 4, drape_steps: 24, max_settle_steps: 16, step_s: 1 / 24, newton_tolerance_m_s: 1e-3, self_contact: true },
  },
  {
    id: "child-beanie",
    label: "Ribbed tubular beanie",
    summary:
      "Body-sized circular 1×1 ribbed beanie drafted for the 92 cm child’s 480 mm head, initialized above the crown with all loops free under gravity and head contact (honest open crown ring, no sewn cap invented).",
    patternJson: beanieDraft.pattern_json as string,
    settings: { sew_steps: 4, drape_steps: 24, max_settle_steps: 16, step_s: 1 / 24, newton_tolerance_m_s: 1e-3, self_contact: true },
  },
];

let sharedBody: { vertices_m: [number, number, number][]; triangles: [number, number, number][] } | null = null;
const chunks: Uint8Array[] = [];
let cursor = 0;
const append = (view: ArrayBufferView) => {
  // Align to 4 bytes so TypedArray views over the unpacked ArrayBuffer never fault.
  const pad = (4 - (cursor % 4)) % 4;
  if (pad) {
    chunks.push(new Uint8Array(pad));
    cursor += pad;
  }
  const offset = cursor;
  const bytes = new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  chunks.push(bytes.slice());
  cursor += bytes.byteLength;
  return offset;
};

let bodyVertsEntry: { offset: number; count: number } | null = null;
let bodyTrisEntry: { offset: number; count: number } | null = null;
const cases = [];

for (const spec of specs) {
  const t0 = performance.now();
  const res = must(
    `drape ${spec.id}`,
    call(
      ftx.knit_drape_json,
      JSON.stringify({
        pattern_json: spec.patternJson,
        material_json: materialJson,
        measurements_json: measurementsJson,
        use_priors: true,
        arm_abduction_deg: ARM_DEG,
        settings: spec.settings,
      }),
      modelBytes,
    ),
  );
  const wallSeconds = Math.round(((performance.now() - t0) / 1000) * 100) / 100;
  const report = res.report;
  const mesh = res.mesh;
  console.log(
    `draped ${spec.id} in ${wallSeconds}s: ${report.surface.vertices} verts, ${report.surface.triangles} tris, ` +
      `${report.sew_steps_run}+${report.drape_steps_run} steps, settled=${report.settled}, ` +
      `max_v=${(report.max_speed_m_s * 1000).toFixed(2)}mm/s, flags=${JSON.stringify(report.flags)}`,
  );

  if (!sharedBody) {
    sharedBody = mesh.body;
    const bv = new Float32Array(sharedBody!.vertices_m.length * 3);
    for (let i = 0; i < sharedBody!.vertices_m.length; i++) {
      bv[i * 3] = sharedBody!.vertices_m[i][0];
      bv[i * 3 + 1] = sharedBody!.vertices_m[i][1];
      bv[i * 3 + 2] = sharedBody!.vertices_m[i][2];
    }
    const bt = new Uint32Array(sharedBody!.triangles.length * 3);
    for (let i = 0; i < sharedBody!.triangles.length; i++) {
      bt[i * 3] = sharedBody!.triangles[i][0];
      bt[i * 3 + 1] = sharedBody!.triangles[i][1];
      bt[i * 3 + 2] = sharedBody!.triangles[i][2];
    }
    bodyVertsEntry = { offset: append(bv), count: bv.length };
    bodyTrisEntry = { offset: append(bt), count: bt.length };
  }

  const gTris = new Uint32Array(mesh.garment.triangles.length * 3);
  for (let i = 0; i < mesh.garment.triangles.length; i++) {
    gTris[i * 3] = mesh.garment.triangles[i][0];
    gTris[i * 3 + 1] = mesh.garment.triangles[i][1];
    gTris[i * 3 + 2] = mesh.garment.triangles[i][2];
  }
  const { kinds, contrast } = classifyVertices(spec.patternJson, mesh.garment.stitch_ids);
  const frames: [number, number, number][][] = mesh.garment.frames_m;
  const n = mesh.garment.stitch_ids.length;
  const deltas = new Int16Array(frames.length * n * 3);
  const prev = new Int32Array(n * 3);
  const scale = 1000 / QUANTUM_MM;
  for (let f = 0; f < frames.length; f++) {
    const base = f * n * 3;
    const pts = frames[f];
    for (let i = 0; i < n; i++) {
      for (let k = 0; k < 3; k++) {
        const q = Math.round(pts[i][k] * scale);
        const d = q - prev[i * 3 + k];
        if (d < -32768 || d > 32767) {
          throw new Error(`${spec.id} frame ${f} delta ${d} overflows i16 at quantum ${QUANTUM_MM} mm`);
        }
        deltas[base + i * 3 + k] = d;
        prev[i * 3 + k] = q;
      }
    }
  }

  cases.push({
    id: spec.id,
    label: spec.label,
    summary: spec.summary,
    pattern_name: report.pattern_name,
    pattern_sha256: report.pattern_sha256,
    receipt_sha256: report.receipt_sha256,
    topology: report.surface.topology,
    placement: report.surface.placement,
    vertices: report.surface.vertices,
    triangles: report.surface.triangles,
    boundary_loops: report.surface.boundary_loops,
    sew_steps_run: report.sew_steps_run,
    drape_steps_run: report.drape_steps_run,
    steps_run: report.steps_run,
    quiet_gravity_steps: report.quiet_gravity_steps,
    newton_iterations: report.newton_iterations,
    unconverged_steps: report.unconverged_steps,
    max_speed_m_s: report.max_speed_m_s,
    settled: report.settled,
    gating: report.flags,
    material_id: report.material.record.id,
    material_evidence: report.material.evidence,
    material_scope: "synthetic-coupled-knit estimated constitutive fixture",
    native_wall_seconds: wallSeconds,
    frame_count: frames.length,
    quantum_mm: QUANTUM_MM,
    arrays: {
      garment_triangles: { offset: append(gTris), count: gTris.length },
      garment_kinds: { offset: append(kinds), count: kinds.length },
      garment_contrast: { offset: append(contrast), count: contrast.length },
      garment_frames_i16: { offset: append(deltas), count: deltas.length },
    },
  });
}

const raw = new Uint8Array(cursor);
let pos = 0;
for (const chunk of chunks) {
  raw.set(chunk, pos);
  pos += chunk.byteLength;
}
const gz = gzipSync(raw, { level: 9 });

const manifest = {
  schema: "ftx-knit-child-drape/1",
  wearer: "92 cm reference child",
  model_sha256: modelSha256,
  arm_abduction_deg: ARM_DEG,
  body_vertices: sharedBody!.vertices_m.length,
  body_triangles: sharedBody!.triangles.length,
  arrays: {
    body_vertices_f32: bodyVertsEntry!,
    body_triangles_u32: bodyTrisEntry!,
  },
  cases,
  scope:
    "Genuine ftx-drape::knit::drape_knit_doc solver runs on the pinned Anny 0.6.1 92 cm public-prior child with synthetic-coupled-knit (Evidence::Estimate). Precomputed off-page and replayed from accepted frames; not a measured yarn or physical fit claim.",
  fit_claimed: false,
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
};

const outDir = new URL("public/exhibits/knit/", here);
mkdirSync(outDir, { recursive: true });
const jsonText = JSON.stringify(manifest, null, 2) + "\n";
writeFileSync(new URL("drape-child.json", outDir), jsonText);
writeFileSync(new URL("drape-child.bin.gz", outDir), gz);
console.log(
  `wrote drape-child.json (${(jsonText.length / 1024).toFixed(1)} KB) and drape-child.bin.gz (${(gz.byteLength / 1024).toFixed(1)} KB)`,
);
