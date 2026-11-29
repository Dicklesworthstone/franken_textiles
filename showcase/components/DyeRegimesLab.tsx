"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import SiteHeader from "./site/SiteHeader";
import SiteFooter from "./site/SiteFooter";
import Crumbs from "./site/Crumbs";
import CodeBlock from "./site/CodeBlock";
import { workbench } from "./site/links";
import "./dye-regimes.css";

type MotifId = "checker" | "botanical" | "horizon";
type ApplicatorId = "piezo" | "dip";

interface ParetoRow {
  regime: string;
  feasible: boolean;
  refusal_reason: string | null;
  expected_delta_e00_p95: number;
  complexity_rank: number;
  rationale: string;
}

interface DyeDriftLedger {
  topology_multiplier: number;
  drift_epsilon: number;
  drift_sigma_eta: number;
  max_stitch_phase_shift: number;
  coherent_course_horizon: number;
  coherent_horizon_circular_stitches: number;
  coherent_horizon_flatbed_stitches: number;
}

interface DyeRunSummary {
  delta_e00_p50: number;
  delta_e00_p95: number;
  gamut_floor_delta_e00: number;
  unreproducible_energy_fraction: number;
  coherent_horizon_circular_stitches: number;
  coherent_horizon_flatbed_stitches: number;
  iterations: number;
  grid: [number, number];
  predicted_stitch_srgb: [number, number, number][];
  pareto_regimes: ParetoRow[];
  hardware_execution_authorized: boolean;
  physical_dyeing_validated: boolean;
  uncertainty_receipt?: {
    schema: string;
    program_sha256?: string;
    machine_sha256?: string;
    qualification_sha256?: string;
    regime?: string;
    optical_measurement_basis?: string;
    drift_ledger?: DyeDriftLedger;
    feature_floor?: {
      sigma_wick_mm: number;
      sigma_wick_stitches: number;
      min_reproducible_feature_mm: number;
      chromatographic_halo_mm: number;
      unreproducible_energy_fraction: number;
    };
    dressed_appearance?: {
      delta_e00_mean: number;
      delta_e00_p50: number;
      delta_e00_p95: number;
      gamut_floor_delta_e00: number;
      aspect_ratio_stretch_bound: number;
      differential_shrinkage_stretch_perturbation_flagged: boolean;
      pore_grin_through_alert_zones: string[];
    };
    gating_flags: string[];
    four_claims: {
      color_fidelity_claimed: boolean;
      visual_realization_swatch_verified?: boolean;
      hardware_execution_authorized?: boolean;
      physical_dyeing_validated?: boolean;
      fit_claimed?: boolean;
      [k: string]: unknown;
    };
    evidence?: string;
    payload_sha256: string;
  };
}

function isFiniteNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

interface StarterDoc {
  schema: string;
  wasm_interface_stamp: string;
  grid: [number, number];
  motifs: Record<MotifId, { label: string; pixels: [number, number, number][] }>;
  presets: Record<string, {
    motif: MotifId;
    applicator: ApplicatorId;
    machine: string;
    wick_mm: number;
    ppm: number;
    drift_sigma_eta: number;
    circular: DyeRunSummary;
    flatbed: DyeRunSummary;
  }>;
}

const DRIFT_PRESETS = [0, 50, 500, 3000] as const;

const REGIME_LABELS: Record<string, string> = {
  regime1_a_stripes: "I-A · 1D Stripes & Ombré",
  regime1_b_circular_pooling: "I-B · Circular Pooling",
  regime2_fiducial_synced: "II · Optical Fiducial Reset (H001)",
  regime3_inline_dancer: "III · Inline Dancer-Arm Piezo",
  regime4_multi_carrier_jacquard: "IV · Multi-Carrier Jacquard",
};

function buildMotifPixels(motif: MotifId, w = 12, h = 12): [number, number, number][] {
  const pixels: [number, number, number][] = [];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (motif === "checker") {
        const hi = (((x >> 1) ^ (y >> 1)) & 1) !== 0;
        pixels.push(hi ? [188, 48, 62] : [238, 224, 186]);
      } else if (motif === "botanical") {
        const isStem = x === 5 || x === 6;
        const isLeaf =
          (y >= 2 && y <= 5 && Math.abs(x - (5 - (5 - y))) <= 1) ||
          (y >= 6 && y <= 9 && Math.abs(x - (6 + (y - 6))) <= 1);
        const isBud = y >= 1 && y <= 2 && x >= 5 && x <= 6;
        if (isBud) pixels.push([195, 90, 56]);
        else if (isStem || isLeaf) pixels.push([33, 90, 74]);
        else pixels.push([240, 231, 208]);
      } else {
        if (y < 5) pixels.push([34, 118, 188]);
        else if (y < 7) pixels.push([224, 166, 48]);
        else pixels.push([38, 66, 74]);
      }
    }
  }
  return pixels;
}

function StitchGridSvg({
  pixels,
  cols,
  rows,
  flipCourses,
  label,
}: {
  pixels: [number, number, number][];
  cols: number;
  rows: number;
  flipCourses: boolean;
  label: string;
}) {
  return (
    <svg
      className="dr-stitch-svg"
      viewBox={`0 0 ${cols * 10} ${rows * 10}`}
      role="img"
      aria-label={label}
    >
      {Array.from({ length: rows }, (_, r) => {
        const course = flipCourses ? rows - 1 - r : r;
        return Array.from({ length: cols }, (_, c) => {
          const rgb = pixels[course * cols + c] ?? [220, 220, 220];
          return (
            <rect
              key={`${r}-${c}`}
              x={c * 10 + 0.5}
              y={r * 10 + 0.5}
              width={9}
              height={9}
              rx={1.5}
              fill={`rgb(${rgb[0]},${rgb[1]},${rgb[2]})`}
            />
          );
        });
      })}
    </svg>
  );
}

export default function DyeRegimesLab() {
  const [starter, setStarter] = useState<StarterDoc | null>(null);
  const [motif, setMotif] = useState<MotifId>("checker");
  const [applicator, setApplicator] = useState<ApplicatorId>("piezo");
  const [ppm, setPpm] = useState<number>(500);
  const [sigmaEta, setSigmaEta] = useState<number>(0.01);
  const [livePair, setLivePair] = useState<{ circular: DyeRunSummary; flatbed: DyeRunSummary } | null>(null);
  const [sourceTag, setSourceTag] = useState<"loading" | "starter" | "live" | "unavailable">("loading");
  const [error, setError] = useState("");
  const workerRef = useRef<Worker | null>(null);
  const serial = useRef(0);

  useEffect(() => () => {
    workerRef.current?.terminate();
    workerRef.current = null;
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    fetch("/labs/dye-regimes-starter.json", { signal: controller.signal })
      .then(async (res) => {
        if (!res.ok) throw new Error("missing starter");
        const doc: StarterDoc = await res.json();
        if (!controller.signal.aborted) {
          setStarter(doc);
          setSourceTag("starter");
        }
      })
      .catch(() => {});
    return () => controller.abort();
  }, []);

  const presetKey = `${motif}:${applicator}:${ppm}`;
  const exactStarter = Math.abs(sigmaEta - 0.01) < 1e-6 ? starter?.presets?.[presetKey] : undefined;

  useEffect(() => {
    if (exactStarter) {
      serial.current += 1;
      setLivePair({ circular: exactStarter.circular, flatbed: exactStarter.flatbed });
      setSourceTag("starter");
      setError("");
      return;
    }
    const id = ++serial.current;
    const pixels = buildMotifPixels(motif, 12, 12);
    const machine = applicator === "dip" ? "dip-3bath" : "piezo-cmyk";
    const wick_mm = applicator === "dip" ? 12.0 : 0.8;
    setSourceTag("loading");
    setError("");
    try {
      workerRef.current ??= new Worker("/labs/dye-regimes-worker.mjs", { type: "module" });
      workerRef.current.onmessage = (event: MessageEvent) => {
        const msg = event.data;
        // The starter branch above bumps `serial` without replacing this handler: a solve it superseded must
        // not overwrite the precomputed starter when it finishes.
        if (!msg || msg.id !== id || id !== serial.current) return;
        // A refusal (or a failed load) has no result for these settings: drop the previous settings' result
        // rather than leave it under the new ε and applicator.
        if (msg.loadError) {
          setLivePair(null);
          setSourceTag("unavailable");
          setError(msg.loadError);
        } else if (msg.error) {
          setLivePair(null);
          setSourceTag("unavailable");
          setError(msg.error);
        } else {
          setLivePair(msg.result);
          setSourceTag("live");
        }
      };
      workerRef.current.onerror = () => {
        workerRef.current?.terminate();
        workerRef.current = null;
        setLivePair(null);
        setSourceTag("unavailable");
        setError("Local Rust WebAssembly dye worker failed to load.");
      };
      workerRef.current.postMessage({
        id,
        request: {
          motif,
          machine,
          width: 12,
          height: 12,
          srgb_u8: pixels,
          drift_eps: ppm * 1e-6,
          drift_sigma_eta: sigmaEta,
          wick_mm,
        },
      });
    } catch (err) {
      setSourceTag("unavailable");
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [motif, applicator, ppm, sigmaEta, exactStarter]);

  const targetPixels = useMemo(
    () => starter?.motifs?.[motif]?.pixels ?? buildMotifPixels(motif, 12, 12),
    [starter, motif],
  );
  const activePair = livePair ?? (exactStarter ? { circular: exactStarter.circular, flatbed: exactStarter.flatbed } : null);
  const circ = activePair?.circular;
  const flat = activePair?.flatbed;
  const wickMm = applicator === "dip" ? 12.0 : 0.8;
  const flatShift = flat?.uncertainty_receipt?.drift_ledger?.max_stitch_phase_shift;
  const flatTopoMult = flat?.uncertainty_receipt?.drift_ledger?.topology_multiplier;

  const cliSnippet = [
    "# 1. Generate a hard-capped dye bleed & fastness calibration swatch (Exp-4)",
    `ftx dye swatch --applicator ${applicator} --yarn synthetic-cotton-120tex --out dye_swatch --json`,
    "",
    "# 2. Optimize & rank all 5 regimes on a synthetic motif (replace with your swatch qual)",
    `ftx dye optimize --machine ${applicator === "dip" ? "dip-3bath" : "piezo-cmyk"} --image motif.png --age-class child --out dye_plan --json`,
  ].join("\n");

  return (
    <>
      <SiteHeader />
      <main id="main" className="dr-page">
        <Crumbs trail={[["Exhibition", "/"], ["Materials", "/sections/materials/"], ["Dyeing regimes"]]} />
        <div className="wrap dr-wrap">
          <div className="dr-heading">
            <div>
              <p className="kicker">Continuous yarn dyeing · Kubelka–Munk + Sobol CVaR</p>
              <h1>Why flatbed photo-knitting <em>tears.</em></h1>
            </div>
            <p>
              Compare the identical synthetic 12×12 stitch motif under <strong>Circular tube</strong> knitting
              (uniform course direction, 1× drift) versus <strong>Flatbed boustrophedon</strong> knitting
              (back-and-forth carriage reversals, 2× adjacent-row zipper shear), plus finite-drop piezo DOD
              versus aqueous dip-bath capillary wicking.
            </p>
          </div>

          <div className="dr-desk">
            <section className="dr-stage-card" aria-label="Side-by-side circular vs flatbed dye prediction">
              <div className="dr-stage-head">
                <span>
                  {sourceTag === "live"
                    ? "Solved live in local Rust WASM"
                    : sourceTag === "loading"
                      ? "Evaluating in local Rust WASM…"
                      : sourceTag === "unavailable"
                        ? "Not solved: see the engine's message"
                        : "Verified WASM starter fixture"}
                  {" · "}
                  <strong>{applicator === "dip" ? "Dip-bath (σ_wick = 12.0 mm)" : "Piezo DOD (σ_wick = 0.8 mm)"}</strong>
                </span>
                <span>ε = {ppm} ppm · σ_η = {sigmaEta.toFixed(3)}</span>
              </div>

              <div className="dr-triptych">
                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>Target motif</strong>
                    <span>12×12 · 144 st</span>
                  </div>
                  <StitchGridSvg
                    pixels={targetPixels}
                    cols={12}
                    rows={12}
                    flipCourses={false}
                    label="Target 12 by 12 synthetic sRGB motif"
                  />
                  <p className="dr-panel-meta">
                    Input <code>TargetRaster</code> (synthetic cotton-120tex prior).
                  </p>
                </article>

                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>Circular tube</strong>
                    <span>1× drift</span>
                  </div>
                  <StitchGridSvg
                    pixels={circ?.predicted_stitch_srgb ?? []}
                    cols={12}
                    rows={12}
                    flipCourses={true}
                    label="Predicted circular tube knit appearance"
                  />
                  <p className="dr-panel-meta">
                    {circ
                      ? `p95 ΔE00 = ${isFiniteNumber(circ.delta_e00_p95) ? circ.delta_e00_p95.toFixed(2) : "—"} · N_max = ${isFiniteNumber(circ.coherent_horizon_circular_stitches) ? circ.coherent_horizon_circular_stitches : "—"} st`
                      : sourceTag === "unavailable" ? "No result" : "Awaiting solver…"}
                  </p>
                </article>

                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>Flatbed carriage</strong>
                    <span>2× zipper shear</span>
                  </div>
                  <StitchGridSvg
                    pixels={flat?.predicted_stitch_srgb ?? []}
                    cols={12}
                    rows={12}
                    flipCourses={true}
                    label="Predicted flatbed boustrophedon knit appearance"
                  />
                  <p className="dr-panel-meta">
                    {flat
                      ? `p95 ΔE00 = ${isFiniteNumber(flat.delta_e00_p95) ? flat.delta_e00_p95.toFixed(2) : "—"} · N_max = ${isFiniteNumber(flat.coherent_horizon_flatbed_stitches) ? flat.coherent_horizon_flatbed_stitches : "—"} st`
                      : sourceTag === "unavailable" ? "No result" : "Awaiting solver…"}
                  </p>
                </article>
              </div>

              <dl className="dr-kpis" aria-live="polite">
                <div>
                  <dt>Coherent horizon (Circ / Flat)</dt>
                  <dd>
                    {isFiniteNumber(circ?.coherent_horizon_circular_stitches) && isFiniteNumber(circ?.coherent_horizon_flatbed_stitches)
                      ? `${circ.coherent_horizon_circular_stitches} / ${circ.coherent_horizon_flatbed_stitches} st`
                      : "—"}
                    <small>144 st garment vs 0.5-st bound</small>
                  </dd>
                </div>
                <div>
                  <dt>Flatbed worst-case shift</dt>
                  <dd>
                    {isFiniteNumber(flatShift) ? `±${flatShift.toFixed(2)} st` : "—"}
                    <small>Topology multiplier {isFiniteNumber(flatTopoMult) ? `${flatTopoMult.toFixed(1)}×` : "—"}</small>
                  </dd>
                </div>
                <div>
                  <dt>Wicking unrecoverable energy</dt>
                  <dd>
                    {isFiniteNumber(flat?.unreproducible_energy_fraction)
                      ? `${(flat.unreproducible_energy_fraction * 100).toFixed(1)}%`
                      : "—"}
                    <small>σ_wick = {wickMm.toFixed(1)} mm ({applicator})</small>
                  </dd>
                </div>
                <div>
                  <dt>Gamut floor (ΔE00)</dt>
                  <dd>
                    {isFiniteNumber(flat?.gamut_floor_delta_e00) ? flat.gamut_floor_delta_e00.toFixed(2) : "—"}
                    <small>Irreducible CMYK substrate floor</small>
                  </dd>
                </div>
              </dl>
            </section>

            <aside className="dr-console" aria-label="Dye physics controls">
              <h2>Drift &amp; wicking controls</h2>

              <label className="dr-field">
                Synthetic motif
                <select value={motif} onChange={(e) => setMotif(e.target.value as MotifId)}>
                  <option value="checker">Checkerboard (high-frequency 2D 12×12)</option>
                  <option value="botanical">Botanical lattice (synthetic two-tone 12×12)</option>
                  <option value="horizon">1D Horizon stripe (course-invariant band)</option>
                </select>
              </label>

              <div className="dr-field">
                <span>Applicator physics</span>
                <div className="dr-seg" role="group" aria-label="Applicator type">
                  <button type="button" aria-pressed={applicator === "piezo"} onClick={() => setApplicator("piezo")}>
                    Piezo DOD (0.8 mm)
                  </button>
                  <button type="button" aria-pressed={applicator === "dip"} onClick={() => setApplicator("dip")}>
                    Dip-bath (12.0 mm)
                  </button>
                </div>
              </div>

              <div className="dr-field">
                <span>Systematic loop-length drift ε</span>
                <div className="dr-seg" role="group" aria-label="Systematic drift presets">
                  {DRIFT_PRESETS.map((v) => (
                    <button key={v} type="button" aria-pressed={ppm === v} onClick={() => setPpm(v)}>
                      {v} ppm
                    </button>
                  ))}
                </div>
              </div>

              <label className="dr-slider">
                <span>Fine drift ε (ppm)</span>
                <output>{ppm} ppm ({(ppm * 1e-4).toFixed(3)}%)</output>
                <input type="range" min={0} max={3000} step={50} value={ppm} onChange={(e) => setPpm(Number(e.target.value))} />
              </label>

              <label className="dr-slider">
                <span>Brownian per-stitch jitter σ_η</span>
                <output>{sigmaEta.toFixed(3)}</output>
                <input type="range" min={0} max={0.025} step={0.0025} value={sigmaEta} onChange={(e) => setSigmaEta(Number(e.target.value))} />
              </label>

              {error && <p className="dr-error" role="alert">{error}</p>}
              <p className="dr-status-line">
                {sourceTag === "starter"
                  ? "Exact precomputed WASM output (change any slider for live browser solve)."
                  : sourceTag === "live"
                    ? "Live Kubelka–Munk + Sobol-CVaR Bertsekas L-BFGS result from ftx_wasm."
                    : sourceTag === "unavailable"
                      ? "No result for these settings; the engine's message is above."
                      : "Running dye_optimize_json in local WebAssembly…"}
              </p>
            </aside>
          </div>

          <div className="dr-details-grid">
            <section aria-label="Five-regime Pareto frontier">
              <h2>Five-regime Pareto scorecard (Flatbed 12×12)</h2>
              <p style={{ margin: "0 0 12px", fontSize: 13.5, lineHeight: 1.58, color: "#3d4a4e" }}>
                Placement error compares the target&apos;s own colours with themselves after each regime&apos;s drift,
                wicking blur or carrier palette. It assumes every colour can be dyed exactly, so it leaves out the dye
                gamut and is not comparable with the solved p95 ΔE00 above, which includes the{" "}
                {isFiniteNumber(flat?.gamut_floor_delta_e00) ? flat.gamut_floor_delta_e00.toFixed(2) : "—"} gamut floor.
                Complexity is the engine&apos;s estimated hardware and operating complexity (1 = simplest).
              </p>
              <div className="dr-table-wrap">
                <table className="dr-table">
                  <thead>
                    <tr>
                      <th>Regime</th>
                      <th>Feasible</th>
                      <th>Placement p95 ΔE00</th>
                      <th>Complexity</th>
                      <th>Physical rationale / refusal</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(flat?.pareto_regimes ?? []).map((row) => (
                      <tr key={row.regime}>
                        <td><strong>{REGIME_LABELS[row.regime] ?? row.regime}</strong></td>
                        <td>
                          <span className="dr-pill" data-ok={row.feasible}>
                            {row.feasible ? "Feasible" : "Refused"}
                          </span>
                        </td>
                        <td className="num">{isFiniteNumber(row.expected_delta_e00_p95) ? row.expected_delta_e00_p95.toFixed(2) : "—"}</td>
                        <td className="num">{isFiniteNumber(row.complexity_rank) ? row.complexity_rank : "—"}</td>
                        <td>{row.refusal_reason ? `${row.refusal_reason}. ${row.rationale}` : row.rationale}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div style={{ marginTop: 18 }}>
                <CodeBlock title="Reproduce identically on the CLI" code={cliSnippet} />
              </div>
            </section>

            <aside className="dr-scope" aria-label="Four Claims and physical honesty boundaries">
              <h2>Four Claims &amp; scope</h2>
              <div className="dr-flags">
                <span>hardware_execution_authorized: false</span>
                <span>physical_dyeing_validated: false</span>
                <span>color_fidelity_claimed: false</span>
                <span>fit_claimed: false</span>
              </div>
              <p>
                All optical cards (`synthetic_cmyk_cotton`), drift ensembles, and target motifs on this page are{" "}
                <strong>strictly synthetic</strong> (`Evidence::Estimate`). Production dyeing requires a physical{" "}
                <code>Exp-4</code> bleed, wash (`ISO 105-C06`), and saliva/perspiration (`DIN 53160` / `ISO 105-E04`)
                qualification swatch before any wearable controller export is unlocked.
              </p>
              <ul className="dr-tags">
                <li>not_simulated: live_plc_pump</li>
                <li>not_simulated: uncalibrated_ink_lot</li>
                <li>not_simulated: physical_wash_fastness</li>
                <li>zero_real_person_pii</li>
              </ul>
              <div className="dr-links">
                <a href={workbench("knit")}>Open the Knitting &amp; Dyeing workbench →</a>
                <a href="/experiments/multiscale-knit/">Inspect Multiscale knit bridge →</a>
              </div>
            </aside>
          </div>
        </div>
      </main>
      <SiteFooter />
    </>
  );
}
