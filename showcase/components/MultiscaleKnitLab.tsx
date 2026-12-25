"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { fullControls } from "./atelier3d/viewControls";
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
    // The document also carries `drape_receipt`, `patch_audit`, `garment_mesh` and `body_mesh`. They are not
    // shown: the mesh is a flat sheet 0.92 m wide hung in front of the body, not this pullover, and the body
    // shows the child's face. `mesh_knit_doc` (crates/ftx-drape/src/knit/surface.rs) refuses the
    // `bottom_up_three_tube_raglan` pathway with "branched sleeve/torso joins need a branch-aware surface; a torso
    // rectangle is not their geometry", so the page shows the draft and no drape of it.
  };
}

function isFiniteNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

// The report's own flags, said plainly. A flag this list does not know shows the report's words.
const FLAG_WORDS: Record<string, [label: string, detail?: string]> = {
  knit_edge_curl: ["The edges curl"],
  knit_hysteresis_drift: ["It does not spring straight back", "The yarns slip past each other, so it relaxes along a different path than it stretched."],
  knit_tight_curvature: ["Very tight curves", "A collar or armhole tighter than ten times the fabric’s thickness would need a closer look."],
  knit_aperiodic_cable: ["Cables and transfers", "Decrease lines and cables break the repeat this model is built on."],
  knit_estimate_evidence_only: ["An estimate, not a measurement", "It stays an estimate until a real swatch has been tested."],
};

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

    // The document's `contacts` are not drawn: those points lie 0.5 mm from one course and 1.0-1.2 mm from the
    // other in this geometry, so they are not where the drawn yarns touch.

    // Painted when the camera moves, not every frame: an endless loop kept the GPU busy, and the page
    // stuttering, while the reader scrolled past. The shared controls give it the site's camera grammar
    // (a plain wheel scrolls the page; Ctrl/⌘ + wheel or a pinch zooms).
    const render = () => renderer.render(scene, camera);
    controls.update();
    const view = fullControls(controls, renderer.domElement, { paint: render });
    controls.addEventListener("change", render);
    render();

    const onResize = () => {
      const nw = host.clientWidth || 380;
      const nh = host.clientHeight || 310;
      camera.aspect = nw / nh;
      camera.updateProjectionMatrix();
      renderer.setSize(nw, nh);
      render();
    };
    window.addEventListener("resize", onResize);

    return () => {
      window.removeEventListener("resize", onResize);
      controls.removeEventListener("change", render);
      view.dispose();
      controls.dispose();
      renderer.dispose();
    };
  }, [state]);

  if (webglFailed) {
    return (
      <div className="mk-viewport" style={{ display: "grid", placeItems: "center", padding: 16 }}>
        <p style={{ margin: 0, fontSize: 13 }}>
          WebGL unavailable: the 4-stitch loop illustration cannot be drawn.
        </p>
      </div>
    );
  }
  return (
    <div className="mk-viewport">
      <div ref={hostRef} style={{ width: "100%", height: "100%" }} />
      <span className="mk-viewport-note">Drag to orbit · illustrated loops</span>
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
      <svg className="mk-curve-svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label="How the pull on the fabric rises as it stretches, lengthways and widthways, until the loops lock">
        <line x1={padL} y1={padT + ph} x2={W - padR} y2={padT + ph} stroke="#737d7e" strokeWidth={1.2} />
        <line x1={padL} y1={padT} x2={padL} y2={padT + ph} stroke="#737d7e" strokeWidth={1.2} />
        <line x1={px(0.45)} y1={padT} x2={px(0.45)} y2={padT + ph} stroke="#a24628" strokeDasharray="4 3" />
        <polyline fill="none" stroke="#a24628" strokeWidth={2.4} points={walePts} />
        <polyline fill="none" stroke="#2b5a4d" strokeWidth={2.2} strokeDasharray="6 4" points={coursePts} />
        <polyline fill="none" stroke="#c88c32" strokeWidth={1.8} strokeDasharray="2 3" points={poinclouxPts} />
        <text x={padL + 6} y={padT + 14} fontSize={10} fill="#a24628" fontFamily="var(--mono)">Lengthways (N/m)</text>
        <text x={padL + 6} y={padT + 27} fontSize={10} fill="#2b5a4d" fontFamily="var(--mono)">Widthways (N/m)</text>
        <text x={padL + 6} y={padT + 40} fontSize={10} fill="#9c6a1b" fontFamily="var(--mono)">Published model (Poincloux 2018)</text>
        <text x={W - padR} y={H - 8} textAnchor="end" fontSize={10} fill="#525d5e" fontFamily="var(--mono)">Stretch (locks up at 0.45)</text>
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
    "# 2. Draft the raglan knit pullover from your washed swatch qualification and the yarn's material digest",
    "ftx knit draft --style pullover --age-class child --measurements meas.json --qual SWATCH_QUAL.json --material-sha256 MATERIAL_SHA256 --out pull_draft --json",
    "",
    "# 3. Audit Poincloux (2018) homogeneous law against 18,141 published sliding rows",
    "ftx knit poincloux --dataset published-sliding --json",
  ].join("\n");

  return (
    <>
      <SiteHeader />
      <main id="main" className="mk-page">
        <Crumbs trail={[["Exhibition", "/"], ["Materials", "/sections/materials/"], ["From loop to pullover"]]} />
        <div className="wrap mk-wrap">
          <div className="mk-heading">
            <div>
              <p className="kicker">Knitting at three sizes</p>
              <h1>From yarn loop <em>to pullover.</em></h1>
            </div>
            <p>
              Four stitches, the fabric they make, and a raglan pullover drafted for a 92 cm toddler: the same knitting,
              seen closer and further away.
            </p>
          </div>

          {doc && rveState ? (
            <div className="mk-bridge">
              {/* Scale 1: an illustration of the loops. No repository command produces this document's
                  clearances, contact forces or Poisson strain, and the drawn centrelines come within 0.42 mm
                  of themselves at the loop necks, under the 0.5 mm yarn diameter. */}
              <section className="mk-card" aria-label="Scale 1: 4-stitch stockinette loop illustration">
                <div className="mk-card-head">
                  <strong>1. Four stitches</strong>
                  <span>Illustration</span>
                </div>
                <RveViewport state={rveState} />
                <div className="mk-controls" role="group" aria-label="Illustrated wale stretch">
                  {doc.scale1_rve.states.map((s, idx) => (
                    <button key={s.stretch_pct} type="button" aria-pressed={stretchIdx === idx} onClick={() => setStretchIdx(idx)}>
                      {s.stretch_pct}% stretch
                    </button>
                  ))}
                </div>
                <ul className="mk-flags-list" aria-label="Loop illustration status" style={{ paddingTop: 14, color: "var(--ink)" }}>
                  <li data-active="true">
                    <strong>Pull on the stitches</strong>
                    <span>
                      Stretch them lengthways to see how the loops change shape. This is a drawing, not a simulation.
                    </span>
                  </li>
                </ul>
              </section>

              {/* Scale 2: Rung 2 Homogenized Card & C011 Honesty */}
              <section className="mk-card is-paper" aria-label="The fabric: how far it stretches">
                <div className="mk-card-head">
                  <strong>2. The fabric they make</strong>
                    <span>{doc.scale2_shell?.rve_card?.evidence ?? "Estimate"}, from a model</span>
                </div>
                <div className="mk-controls" role="group" aria-label="Constitutive curve mode">
                  <button type="button" aria-pressed={curveMode === "membrane"} onClick={() => setCurveMode("membrane")}>
                    Stretch
                  </button>
                  <button type="button" aria-pressed={curveMode === "bending"} onClick={() => setCurveMode("bending")}>
                    Curl
                  </button>
                </div>
                <div className="mk-svg-stage">
                  <ConstitutiveSvg shell={doc.scale2_shell} mode={curveMode} />
                </div>
                <ul className="mk-flags-list" aria-label="How far to trust this fabric">
                  {(doc.scale2_shell?.c011_honesty_flags ?? []).map((f) => (
                    <li key={f.id} data-active={f.active}>
                      <strong>{FLAG_WORDS[f.id]?.[0] ?? f.label}{f.active ? "" : " · not in this fabric"}</strong>
                      <span>{FLAG_WORDS[f.id]?.[1] ?? f.detail.replace("Drape measured edge curl =", "Simulated curl at the edge:")}</span>
                    </li>
                  ))}
                </ul>
              </section>

              {/* Scale 3: the raglan pullover as drafted; the drape engine does not drape it yet */}
              <section className="mk-card is-paper" aria-label="Scale 3: Raglan pullover drafted for a synthetic toddler">
                <div className="mk-card-head">
                  <strong>3. The pullover</strong>
                    <span>92 cm child</span>
                </div>
                <dl className="mk-metrics">
                  <div>
                    <dt>Stitches / transfers</dt>
                    <dd>
                      {isFiniteNumber(doc.scale3_garment?.draft_summary?.stitches) ? doc.scale3_garment.draft_summary.stitches.toLocaleString() : "—"} /{" "}
                      {isFiniteNumber(doc.scale3_garment?.draft_summary?.transfers) ? doc.scale3_garment.draft_summary.transfers : "—"}
                    </dd>
                  </div>
                  <div>
                    <dt>Chest stitches</dt>
                    <dd>{isFiniteNumber(doc.scale3_garment?.draft_summary?.chest_stitch_count) ? doc.scale3_garment.draft_summary.chest_stitch_count : "—"}</dd>
                  </div>
                  <div>
                    <dt>Chest, off target by</dt>
                    <dd>{doc.scale3_garment?.draft_summary?.chest_girth_residual_mm ? `${doc.scale3_garment.draft_summary.chest_girth_residual_mm} mm` : "—"}</dd>
                  </div>
                  <div>
                    <dt>Longest float</dt>
                    <dd>{isFiniteNumber(doc.scale3_garment?.draft_summary?.max_float_mm) ? `${doc.scale3_garment.draft_summary.max_float_mm.toFixed(1)} mm` : "—"}</dd>
                  </div>
                </dl>
                <ul className="mk-flags-list" aria-label="Pullover draft basis">
                  <li data-active="true">
                    <strong>Example tension, 24 × 32 per 100 mm</strong>
                    <span>
                      Draft from a washed swatch of your own yarn and the counts follow it.
                    </span>
                  </li>
                  <li data-active="true">
                    <strong>Planned for a Kniterate, seven needles to the inch</strong>
                    <span>
                      Knitted bottom-up as three tubes, body and two sleeves, joined at the raglan.
                    </span>
                  </li>
                </ul>
              </section>
            </div>
          ) : (
            <p role="status">Loading the multiscale knit report…</p>
          )}

          <div className="mk-details">
            <section aria-label="Reproduce on the CLI">
              <h2>Checked against measured knitting</h2>
              {doc && (
                <p style={{ fontSize: 14.5, lineHeight: 1.6, color: "#3d4a4e", marginTop: 0 }}>
                  Checked against Poincloux et al. (2018) <code>published-sliding</code> data, 18,141 measured rows:
                  loading RMSE {isFiniteNumber(doc.scale2_shell?.poincloux_empirical_audit?.loading_fit_rmse_n) ? doc.scale2_shell.poincloux_empirical_audit.loading_fit_rmse_n.toFixed(4) : "—"} N fitted,{" "}
                  {isFiniteNumber(doc.scale2_shell?.poincloux_empirical_audit?.loading_held_out_rmse_n) ? doc.scale2_shell.poincloux_empirical_audit.loading_held_out_rmse_n.toFixed(4) : "—"} N held out.
                  {" "}The held-out stretches miss their limit, so the third command ends with exit code 2.
                </p>
              )}
              <CodeBlock title="Do the same on the command line" code={cliSnippet} />
            </section>

            <aside className="mk-scope" aria-label="Knit it yourself">
              <h2>Knit it yourself</h2>
              <p>
                Open the knitting workbench to draft, check and export knits from your own swatch and measurements.
              </p>
              <div className="mk-links">
                <a href={workbench("knit")}>Open the Knitting &amp; Dyeing workbench →</a>
                <a href="/experiments/dye-regimes/">Dyeing methods: a picture in one yarn →</a>
              </div>
            </aside>
          </div>
        </div>
      </main>
      <SiteFooter />
    </>
  );
}
