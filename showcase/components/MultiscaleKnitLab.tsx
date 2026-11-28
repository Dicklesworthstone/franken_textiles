"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import SiteHeader from "./site/SiteHeader";
import SiteFooter from "./site/SiteFooter";
import Crumbs from "./site/Crumbs";
import CodeBlock from "./site/CodeBlock";
import { workbench } from "./site/links";
import "./multiscale-knit.css";

interface RveState {
  stretch_pct: number;
  strain_wale: number;
  strain_course_free: number;
  wale_pitch_mm: number;
  course_pitch_mm: number;
  yarn_radius_mm: number;
  min_clearance_mm: number;
  ipc_contact_force_n: number;
  isotopy_valid: boolean;
  pairwise_linking_number: number;
  courses: { row: number; points_mm: [number, number, number][] }[];
  contacts: { pos_mm: [number, number, number]; gap_mm: number; force_n: number }[];
}

interface MultiscaleDoc {
  schema: string;
  synthetic: boolean;
  wearer: {
    label: string;
    stature_mm: number;
    chest_mm: number;
    waist_mm: number;
    provenance: string;
    age_class: string;
  };
  four_claims: {
    hardware_execution_authorized: boolean;
    physical_knitting_validated: boolean;
    fit_claimed: boolean;
    rve_card_evidence: string;
  };
  scale1_rve: {
    title: string;
    topology_cert: {
      kernel: string;
      isotopy_valid: boolean;
      linking_number: number;
      min_clearance_at_rest_mm: number;
    };
    states: RveState[];
  };
  scale2_shell: {
    title: string;
    rve_card: {
      schema: string;
      id: string;
      evidence: string;
      membrane: { q11: number; q22: number; q12: number; q66: number; e1_jam: number; e2_jam: number };
      bending: { d_plus: number[]; d_minus: number[]; kappa0: number[]; delta_kappa: number };
    };
    membrane_curve: {
      strain: number;
      wale_stress_n_m: number;
      course_stress_n_m: number;
      wale_jamming_margin: number;
      pore_open_fraction: number;
    }[];
    bending_curve: { kappa_1_m: number; moment_wale_mn_m: number; moment_course_mn_m: number }[];
    poincloux_surrogate: {
      strain_wale: number;
      tension_loading_n_m: number;
      tension_unloading_n_m: number;
      jamming_ratio: number;
    }[];
    poincloux_empirical_audit: {
      held_out_agreement: boolean;
      loading_fit_rmse_n: number;
      loading_held_out_rmse_n: number;
      unloading_refusal: string;
    };
    c011_honesty_flags: { id: string; active: boolean; label: string; detail: string }[];
  };
  scale3_garment: {
    title: string;
    draft_summary: {
      machine: string;
      style: string;
      stitches: number;
      transfers: number;
      max_float_mm: number;
      pathway: string;
      chest_stitch_count: number;
      chest_girth_residual_mm: string;
    };
    drape_receipt: {
      schema: string;
      evidence: string;
      gating_flags: string[];
      crease_risk: number;
      edge_curl_rad: number;
      jamming_margin: number;
      max_strain_ratio: number;
      payload_sha256: string;
    };
    patch_audit: {
      zone: string;
      selected_triangles: number;
      energy_density_j_m2: number;
      estimated_peak_yarn_tension_n: number;
      pore_open_fraction: number;
      jamming_margin: number;
    };
    garment_mesh: {
      vertices_m: [number, number, number][];
      triangles: [number, number, number][];
      zones: { selvedge: number; chestPatch: number }[];
    };
    body_mesh: {
      vertices_m: [number, number, number][];
      triangles: [number, number, number][];
    };
  };
}

function isFiniteNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

function RveViewport({ state }: { state: RveState }) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [webglFailed, setWebglFailed] = useState(false);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      setWebglFailed(true);
      return;
    }
    const w = host.clientWidth || 380;
    const h = host.clientHeight || 310;
    renderer.setSize(w, h);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    host.innerHTML = "";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(36, w / h, 0.1, 200);
    camera.position.set(0, -13, 10);
    camera.up.set(0, 0, 1);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.target.set(0, 0, 0);

    scene.add(new THREE.AmbientLight(0xfff4e2, 1.35));
    const dir1 = new THREE.DirectionalLight(0xffffff, 1.4);
    dir1.position.set(8, -10, 14);
    scene.add(dir1);

    const mats = [
      new THREE.MeshStandardMaterial({ color: 0xffba8c, roughness: 0.48, metalness: 0.05 }),
      new THREE.MeshStandardMaterial({ color: 0x7fd1bd, roughness: 0.48, metalness: 0.05 }),
    ];
    for (const c of state.courses) {
      const curve = new THREE.CatmullRomCurve3(
        c.points_mm.map(([x, y, z]) => new THREE.Vector3(x, y, z)),
      );
      const geom = new THREE.TubeGeometry(curve, 64, state.yarn_radius_mm, 12, false);
      scene.add(new THREE.Mesh(geom, mats[c.row % mats.length]));
    }

    const contactMat = new THREE.MeshStandardMaterial({ color: 0xe55a3c, emissive: 0x551100 });
    const contactForce = isFiniteNumber(state.ipc_contact_force_n) ? state.ipc_contact_force_n : 0;
    const contactGeom = new THREE.SphereGeometry(0.18 + Math.min(0.16, contactForce * 0.12), 14, 14);
    for (const pt of state.contacts) {
      const m = new THREE.Mesh(contactGeom, contactMat);
      m.position.set(pt.pos_mm[0], pt.pos_mm[1], pt.pos_mm[2]);
      scene.add(m);
    }

    let raf = 0;
    const render = () => {
      controls.update();
      renderer.render(scene, camera);
      raf = requestAnimationFrame(render);
    };
    render();

    const onResize = () => {
      const nw = host.clientWidth || 380;
      const nh = host.clientHeight || 310;
      camera.aspect = nw / nh;
      camera.updateProjectionMatrix();
      renderer.setSize(nw, nh);
    };
    window.addEventListener("resize", onResize);

    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", onResize);
      controls.dispose();
      renderer.dispose();
    };
  }, [state]);

  if (webglFailed) {
    return (
      <div className="mk-viewport" style={{ display: "grid", placeItems: "center", padding: 16 }}>
        <p style={{ margin: 0, fontSize: 13 }}>
          WebGL unavailable — 4-stitch RVE clearance {isFiniteNumber(state?.min_clearance_mm) ? state.min_clearance_mm.toFixed(3) : "—"} mm.
        </p>
      </div>
    );
  }
  return (
    <div className="mk-viewport">
      <div ref={hostRef} style={{ width: "100%", height: "100%" }} />
      <span className="mk-viewport-note">Drag to orbit · red spheres = C-IPC contacts</span>
    </div>
  );
}

function GarmentViewport({
  data,
  overlay,
}: {
  data: MultiscaleDoc["scale3_garment"];
  overlay: "c011" | "patch";
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [webglFailed, setWebglFailed] = useState(false);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      setWebglFailed(true);
      return;
    }
    const w = host.clientWidth || 380;
    const h = host.clientHeight || 310;
    renderer.setSize(w, h);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    host.innerHTML = "";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(34, w / h, 0.02, 20);
    camera.position.set(0.18, -1.08, 0.25);
    camera.up.set(0, 0, 1);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.target.set(0, -0.08, 0.14);

    scene.add(new THREE.AmbientLight(0xfff4e2, 1.15));
    const key = new THREE.DirectionalLight(0xffffff, 1.35);
    key.position.set(1.2, -1.8, 2.0);
    scene.add(key);

    // Body mesh (synthetic 92 cm public-prior Anny toddler)
    const bPos = new Float32Array(data.body_mesh.vertices_m.length * 3);
    data.body_mesh.vertices_m.forEach(([x, y, z], i) => {
      bPos[i * 3] = x;
      bPos[i * 3 + 1] = y;
      bPos[i * 3 + 2] = z;
    });
    const bIdx = new Uint32Array(data.body_mesh.triangles.flat());
    const bGeom = new THREE.BufferGeometry();
    bGeom.setAttribute("position", new THREE.BufferAttribute(bPos, 3));
    bGeom.setIndex(new THREE.BufferAttribute(bIdx, 1));
    bGeom.computeVertexNormals();
    scene.add(
      new THREE.Mesh(
        bGeom,
        new THREE.MeshStandardMaterial({ color: 0xc9beab, roughness: 0.85, side: THREE.DoubleSide }),
      ),
    );

    // Garment mesh (settled Rung 2 knit panel)
    const gPos = new Float32Array(data.garment_mesh.vertices_m.length * 3);
    const gCol = new Float32Array(data.garment_mesh.vertices_m.length * 3);
    data.garment_mesh.vertices_m.forEach(([x, y, z], i) => {
      gPos[i * 3] = x;
      gPos[i * 3 + 1] = y;
      gPos[i * 3 + 2] = z;
      const zone = data.garment_mesh.zones?.[i];
      const highlight = zone ? (overlay === "c011" ? zone.selvedge > 0.5 : zone.chestPatch > 0.5) : false;
      if (highlight) {
        gCol[i * 3] = 0.88;
        gCol[i * 3 + 1] = 0.42;
        gCol[i * 3 + 2] = 0.24;
      } else {
        gCol[i * 3] = 0.19;
        gCol[i * 3 + 1] = 0.45;
        gCol[i * 3 + 2] = 0.40;
      }
    });
    const gIdx = new Uint32Array(data.garment_mesh.triangles.flat());
    const gGeom = new THREE.BufferGeometry();
    gGeom.setAttribute("position", new THREE.BufferAttribute(gPos, 3));
    gGeom.setAttribute("color", new THREE.BufferAttribute(gCol, 3));
    gGeom.setIndex(new THREE.BufferAttribute(gIdx, 1));
    gGeom.computeVertexNormals();
    scene.add(
      new THREE.Mesh(
        gGeom,
        new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.65, side: THREE.DoubleSide }),
      ),
    );

    let raf = 0;
    const render = () => {
      controls.update();
      renderer.render(scene, camera);
      raf = requestAnimationFrame(render);
    };
    render();

    const onResize = () => {
      const nw = host.clientWidth || 380;
      const nh = host.clientHeight || 310;
      camera.aspect = nw / nh;
      camera.updateProjectionMatrix();
      renderer.setSize(nw, nh);
    };
    window.addEventListener("resize", onResize);

    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", onResize);
      controls.dispose();
      renderer.dispose();
    };
  }, [data, overlay]);

  if (webglFailed) {
    return (
      <div className="mk-viewport" style={{ display: "grid", placeItems: "center", padding: 16 }}>
        <p style={{ margin: 0, fontSize: 13 }}>WebGL unavailable — 92 cm Anny toddler mesh ({data.garment_mesh?.triangles?.length ?? 0} knit tris).</p>
      </div>
    );
  }
  return (
    <div className="mk-viewport">
      <div ref={hostRef} style={{ width: "100%", height: "100%" }} />
      <span className="mk-viewport-note">
        {overlay === "c011" ? "Orange = C011 selvedge curl zone" : "Orange = Rung 1 chest audit patch"}
      </span>
    </div>
  );
}

function ConstitutiveSvg({
  shell,
  mode,
}: {
  shell: MultiscaleDoc["scale2_shell"];
  mode: "membrane" | "bending";
}) {
  const W = 380, H = 220, padL = 44, padR = 16, padT = 16, padB = 34;
  const pw = W - padL - padR;
  const ph = H - padT - padB;

  if (mode === "membrane") {
    const maxS = 400;
    const maxE = 0.42;
    const px = (e: number) => padL + (e / maxE) * pw;
    const py = (s: number) => padT + ph - (Math.min(maxS, s) / maxS) * ph;
    const walePts = (shell.membrane_curve ?? [])
      .filter((p) => isFiniteNumber(p.strain) && isFiniteNumber(p.wale_stress_n_m))
      .map((p) => `${px(p.strain).toFixed(1)},${py(p.wale_stress_n_m).toFixed(1)}`)
      .join(" ");
    const coursePts = (shell.membrane_curve ?? [])
      .filter((p) => isFiniteNumber(p.strain) && isFiniteNumber(p.course_stress_n_m))
      .map((p) => `${px(p.strain).toFixed(1)},${py(p.course_stress_n_m).toFixed(1)}`)
      .join(" ");
    const poinclouxPts = (shell.poincloux_surrogate ?? [])
      .filter((p) => isFiniteNumber(p.strain_wale) && isFiniteNumber(p.tension_loading_n_m))
      .map((p) => `${px(p.strain_wale).toFixed(1)},${py(p.tension_loading_n_m).toFixed(1)}`)
      .join(" ");
    return (
      <svg className="mk-curve-svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label="Rung 2 homogenized knit membrane jamming curve">
        <line x1={padL} y1={padT + ph} x2={W - padR} y2={padT + ph} stroke="#737d7e" strokeWidth={1.2} />
        <line x1={padL} y1={padT} x2={padL} y2={padT + ph} stroke="#737d7e" strokeWidth={1.2} />
        <line x1={px(0.45)} y1={padT} x2={px(0.45)} y2={padT + ph} stroke="#a24628" strokeDasharray="4 3" />
        <polyline fill="none" stroke="#a24628" strokeWidth={2.4} points={walePts} />
        <polyline fill="none" stroke="#2b5a4d" strokeWidth={2.2} strokeDasharray="6 4" points={coursePts} />
        <polyline fill="none" stroke="#c88c32" strokeWidth={1.8} strokeDasharray="2 3" points={poinclouxPts} />
        <text x={padL + 6} y={padT + 14} fontSize={10} fill="#a24628" fontFamily="var(--mono)">Wale Q11+jamming (N/m)</text>
        <text x={padL + 6} y={padT + 27} fontSize={10} fill="#2b5a4d" fontFamily="var(--mono)">Course Q22 (N/m)</text>
        <text x={padL + 6} y={padT + 40} fontSize={10} fill="#9c6a1b" fontFamily="var(--mono)">Poincloux Rung-3 prior</text>
        <text x={W - padR} y={H - 8} textAnchor="end" fontSize={10} fill="#525d5e" fontFamily="var(--mono)">Green strain E (jam e1=0.45)</text>
      </svg>
    );
  }

  const maxK = 40;
  const maxM = 2.6;
  const px = (k: number) => padL + ((k + maxK) / (2 * maxK)) * pw;
  const py = (m: number) => padT + ph / 2 - (m / maxM) * (ph / 2);
  const wPts = (shell.bending_curve ?? [])
    .filter((p) => isFiniteNumber(p.kappa_1_m) && isFiniteNumber(p.moment_wale_mn_m))
    .map((p) => `${px(p.kappa_1_m).toFixed(1)},${py(p.moment_wale_mn_m).toFixed(1)}`)
    .join(" ");
  const cPts = (shell.bending_curve ?? [])
    .filter((p) => isFiniteNumber(p.kappa_1_m) && isFiniteNumber(p.moment_course_mn_m))
    .map((p) => `${px(p.kappa_1_m).toFixed(1)},${py(p.moment_course_mn_m).toFixed(1)}`)
    .join(" ");
  return (
    <svg className="mk-curve-svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label="C3 asymmetric knit bending response">
      <line x1={padL} y1={padT + ph / 2} x2={W - padR} y2={padT + ph / 2} stroke="#9aa3a0" strokeDasharray="3 3" />
      <line x1={px(0)} y1={padT} x2={px(0)} y2={padT + ph} stroke="#9aa3a0" strokeDasharray="3 3" />
      <polyline fill="none" stroke="#a24628" strokeWidth={2.4} points={wPts} />
      <polyline fill="none" stroke="#2b5a4d" strokeWidth={2.2} strokeDasharray="6 4" points={cPts} />
      <text x={padL + 6} y={padT + 14} fontSize={10} fill="#a24628" fontFamily="var(--mono)">Wale C³ moment (κ₀=+12 m⁻¹)</text>
      <text x={padL + 6} y={padT + 27} fontSize={10} fill="#2b5a4d" fontFamily="var(--mono)">Course C³ moment (κ₀=−18 m⁻¹)</text>
      <text x={W - padR} y={H - 8} textAnchor="end" fontSize={10} fill="#525d5e" fontFamily="var(--mono)">Curvature κ (m⁻¹)</text>
    </svg>
  );
}

export default function MultiscaleKnitLab() {
  const [doc, setDoc] = useState<MultiscaleDoc | null>(null);
  const [stretchIdx, setStretchIdx] = useState<number>(0);
  const [curveMode, setCurveMode] = useState<"membrane" | "bending">("membrane");
  const [overlay, setOverlay] = useState<"c011" | "patch">("c011");

  useEffect(() => {
    const controller = new AbortController();
    fetch("/materials/multiscale-knit.json", { signal: controller.signal })
      .then((res) => res.json())
      .then((data: MultiscaleDoc) => {
        if (!controller.signal.aborted) setDoc(data);
      })
      .catch(() => {});
    return () => controller.abort();
  }, []);

  const rveState = useMemo(() => doc?.scale1_rve.states[stretchIdx] ?? doc?.scale1_rve.states[0], [doc, stretchIdx]);

  const cliSnippet = [
    "# 1. Generate synthetic public-prior 92 cm / 30-month toddler measurements",
    "ftx measure reference --stature-mm 920 --age-months 30 --out meas.json",
    "",
    "# 2. Draft & drape the raglan knit pullover on the fitted Anny body + C011 selvedge patch audit",
    "ftx knit draft --style pullover --age-class child --measurements meas.json --qual knit_qual.json --out pull_draft --json",
    "ftx drape pull_draft/pattern.knit.json --measurements meas.json --qual knit_qual.json --audit-patch selvedge --out drape_pull --json",
    "",
    "# 3. Audit Poincloux (2018) homogeneous law against 18,141 published sliding rows",
    "ftx knit poincloux --dataset published-sliding --json",
  ].join("\n");

  return (
    <>
      <SiteHeader />
      <main id="main" className="mk-page">
        <Crumbs trail={[["Exhibition", "/"], ["Materials", "/sections/materials/"], ["Multiscale knit bridge"]]} />
        <div className="wrap mk-wrap">
          <div className="mk-heading">
            <div>
              <p className="kicker">Rung 1 C-IPC RVE · Rung 2 shell · Synthetic Anny body</p>
              <h1>Multiscale <em>yarn-to-garment</em> bridge.</h1>
            </div>
            <p>
              Trace how a 4-stitch stockinette yarn complex (Scale 1, certified crossing topology and C-IPC loop
              contacts) feeds a homogenized `CoupledKnitMembrane` &amp; `C³` asymmetric bending card (Scale 2,{" "}
              <code>Evidence::Estimate</code> / <code>MODEL_FIT</code>) draped onto the public-prior 92 cm synthetic
              toddler Anny body (Scale 3).
            </p>
          </div>

          {doc && rveState ? (
            <div className="mk-bridge">
              {/* Scale 1: Rung 1 4-stitch C-IPC RVE */}
              <section className="mk-card" aria-label="Scale 1: 4-stitch C-IPC yarn RVE">
                <div className="mk-card-head">
                  <strong>1. Rung 1 · 4-stitch RVE</strong>
                  <span>fs-tangle + C-IPC</span>
                </div>
                <RveViewport state={rveState} />
                <div className="mk-controls" role="group" aria-label="RVE uniaxial wale stretch">
                  {doc.scale1_rve.states.map((s, idx) => (
                    <button key={s.stretch_pct} type="button" aria-pressed={stretchIdx === idx} onClick={() => setStretchIdx(idx)}>
                      {s.stretch_pct}% stretch
                    </button>
                  ))}
                </div>
                <dl className="mk-metrics">
                  <div>
                    <dt>Isotopy &amp; linking</dt>
                    <dd>{rveState.isotopy_valid ? `Valid (lk=${rveState.pairwise_linking_number})` : "Invalid"}</dd>
                  </div>
                  <div>
                    <dt>Min yarn clearance</dt>
                    <dd>{isFiniteNumber(rveState.min_clearance_mm) ? `${rveState.min_clearance_mm.toFixed(3)} mm` : "—"}</dd>
                  </div>
                  <div>
                    <dt>C-IPC barrier force</dt>
                    <dd>{isFiniteNumber(rveState.ipc_contact_force_n) ? `${rveState.ipc_contact_force_n.toFixed(3)} N` : "—"}</dd>
                  </div>
                  <div>
                    <dt>Transverse ε_c (Poisson)</dt>
                    <dd>{isFiniteNumber(rveState.strain_course_free) ? `${(rveState.strain_course_free * 100).toFixed(2)}%` : "—"}</dd>
                  </div>
                </dl>
              </section>

              {/* Scale 2: Rung 2 Homogenized Card & C011 Honesty */}
              <section className="mk-card is-paper" aria-label="Scale 2: Rung 2 homogenized shell card">
                <div className="mk-card-head">
                  <strong>2. Rung 2 · Homogenized card</strong>
                  <span>{doc.scale2_shell?.rve_card?.evidence ?? "Estimate"} / MODEL_FIT</span>
                </div>
                <div className="mk-controls" role="group" aria-label="Constitutive curve mode">
                  <button type="button" aria-pressed={curveMode === "membrane"} onClick={() => setCurveMode("membrane")}>
                    Jamming hull
                  </button>
                  <button type="button" aria-pressed={curveMode === "bending"} onClick={() => setCurveMode("bending")}>
                    C³ asymmetric curl
                  </button>
                </div>
                <div className="mk-svg-stage">
                  <ConstitutiveSvg shell={doc.scale2_shell} mode={curveMode} />
                </div>
                <ul className="mk-flags-list" aria-label="C011 homogenization honesty flags">
                  {(doc.scale2_shell?.c011_honesty_flags ?? []).map((f) => (
                    <li key={f.id} data-active={f.active}>
                      <strong>{f.active ? "ACTIVE · " : "CLEAR · "}{f.label}</strong>
                      <span>{f.detail}</span>
                    </li>
                  ))}
                </ul>
              </section>

              {/* Scale 3: Dressed Synthetic Toddler Pullover */}
              <section className="mk-card" aria-label="Scale 3: Dressed synthetic toddler pullover">
                <div className="mk-card-head">
                  <strong>3. Synthetic toddler drape</strong>
                  <span>92 cm Anny prior</span>
                </div>
                <GarmentViewport data={doc.scale3_garment} overlay={overlay} />
                <div className="mk-controls" role="group" aria-label="Garment overlay mode">
                  <button type="button" aria-pressed={overlay === "c011"} onClick={() => setOverlay("c011")}>
                    C011 curl zones
                  </button>
                  <button type="button" aria-pressed={overlay === "patch"} onClick={() => setOverlay("patch")}>
                    Chest audit patch
                  </button>
                </div>
                <dl className="mk-metrics">
                  <div>
                    <dt>Drafted stitches / xfers</dt>
                    <dd>
                      {isFiniteNumber(doc.scale3_garment?.draft_summary?.stitches) ? doc.scale3_garment.draft_summary.stitches.toLocaleString() : "—"} /{" "}
                      {isFiniteNumber(doc.scale3_garment?.draft_summary?.transfers) ? doc.scale3_garment.draft_summary.transfers : "—"}
                    </dd>
                  </div>
                  <div>
                    <dt>Selvedge curl (rad)</dt>
                    <dd>{isFiniteNumber(doc.scale3_garment?.drape_receipt?.edge_curl_rad) ? doc.scale3_garment.drape_receipt.edge_curl_rad.toFixed(3) : "—"}</dd>
                  </div>
                  <div>
                    <dt>Jamming margin</dt>
                    <dd>{isFiniteNumber(doc.scale3_garment?.drape_receipt?.jamming_margin) ? doc.scale3_garment.drape_receipt.jamming_margin.toFixed(4) : "—"}</dd>
                  </div>
                  <div>
                    <dt>Patch pore open</dt>
                    <dd>{isFiniteNumber(doc.scale3_garment?.patch_audit?.pore_open_fraction) ? `${(doc.scale3_garment.patch_audit.pore_open_fraction * 100).toFixed(2)}%` : "—"}</dd>
                  </div>
                </dl>
              </section>
            </div>
          ) : (
            <p role="status">Loading synthetic multiscale knit report…</p>
          )}

          <div className="mk-details">
            <section aria-label="Reproduce on the CLI">
              <h2>Reproduce &amp; empirical audit</h2>
              {doc && (
                <p style={{ fontSize: 14.5, lineHeight: 1.6, color: "#3d4a4e", marginTop: 0 }}>
                  Against Poincloux et al. (2018) <code>published-sliding</code> (18,141 measured rows), loading RMSE
                  is {isFiniteNumber(doc.scale2_shell?.poincloux_empirical_audit?.loading_fit_rmse_n) ? doc.scale2_shell.poincloux_empirical_audit.loading_fit_rmse_n.toFixed(4) : "—"} N (fit) /{" "}
                  {isFiniteNumber(doc.scale2_shell?.poincloux_empirical_audit?.loading_held_out_rmse_n) ? doc.scale2_shell.poincloux_empirical_audit.loading_held_out_rmse_n.toFixed(4) : "—"} N (held-out), while
                  the low-strain unloading branch refuses fail-closed (<code>held_out_agreement: false</code>):{" "}
                  {doc.scale2_shell?.poincloux_empirical_audit?.unloading_refusal ?? "—"}.
                </p>
              )}
              <CodeBlock title="Reproduce identically on the CLI" code={cliSnippet} />
            </section>

            <aside className="mk-scope" aria-label="Four Claims and synthetic body disclosure">
              <h2>Four Claims &amp; disclosures</h2>
              <div className="mk-badges">
                <span>hardware_execution_authorized: false</span>
                <span>physical_knitting_validated: false</span>
                <span>fit_claimed: false</span>
                <span>rve_card_evidence: MODEL_FIT / Estimate</span>
              </div>
              <p>
                {doc?.wearer?.label ?? "Synthetic public-prior toddler (92 cm, 30 months)"} ·{" "}
                {doc?.wearer?.provenance ?? "MODEL_FIT"}. Every constitutive curve stays tagged{" "}
                <code>Evidence::Estimate</code>; physical fit and drape fidelity require knitting a physical{" "}
                <code>KnitSwatchQualification</code> coupon and wearing a physical muslin. Zero real-person
                measurements, photos, or unbenchmarked speed claims appear anywhere in this exhibit.
              </p>
              <div className="mk-links">
                <a href={workbench("knit")}>Open the Knitting &amp; Dyeing workbench →</a>
                <a href="/experiments/dye-regimes/">Compare Dyeing regimes →</a>
              </div>
            </aside>
          </div>
        </div>
      </main>
      <SiteFooter />
    </>
  );
}
