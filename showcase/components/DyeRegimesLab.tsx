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
  regime1_a_stripes: "Stripes and ombré",
  regime1_b_circular_pooling: "Planned pooling",
  regime2_fiducial_synced: "Marks on the yarn, read by a sensor",
  regime3_inline_dancer: "Dyed as it is knitted",
  regime4_multi_carrier_jacquard: "One yarn for each colour",
};

// The engine admits each method on one condition: [why it works, what is missing when it does not].
const REGIME_WHY: Record<string, [works: string, missing: string]> = {
  regime1_a_stripes: ["Each row is a single colour, so slip along the row does not show. It draws stripes only.", ""],
  regime1_b_circular_pooling: ["The colours are planned before knitting and nothing corrects the slip on the way.", "The picture has more stitches than the yarn stays in step for."],
  regime2_fiducial_synced: ["A sensor finds marks on the yarn and brings the picture back in line.", "This machine has no sensor for the marks."],
  regime3_inline_dancer: ["The yarn is dyed on its way to the needles, so it is never wound up and unwound again.", "This machine cannot hold a loop of yarn between the dyeing and the knitting."],
  regime4_multi_carrier_jacquard: ["Every colour has its own yarn, so there is nothing to slip.", "This machine carries only one yarn."],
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
  const [starterReady, setStarterReady] = useState(false);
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
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!controller.signal.aborted) {
          setStarterReady(true);
        }
      });
    return () => controller.abort();
  }, []);

  const presetKey = `${motif}:${applicator}:${ppm}`;
  const exactStarter = Math.abs(sigmaEta - 0.01) < 1e-6 ? starter?.presets?.[presetKey] : undefined;

  useEffect(() => {
    if (!starterReady) return;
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
        if (id !== serial.current) return;
        setLivePair(null);
        setSourceTag("unavailable");
        setError("The dye calculator could not load. Reload the page to try again.");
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
      if (id === serial.current) {
        setLivePair(null);
        setSourceTag("unavailable");
        setError(err instanceof Error ? err.message : String(err));
      }
    }
  }, [motif, applicator, ppm, sigmaEta, exactStarter, starterReady]);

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
              <p className="kicker">Yarn dyed in one run</p>
              <h1>Why flatbed photo-knitting <em>tears.</em></h1>
            </div>
            <p>
              Dye one long yarn so that its colours fall into a picture as it is knitted. On a{" "}
              <strong>circular machine</strong> every row runs the same way; on a <strong>flatbed</strong> each row turns
              back on the last, which doubles any slip between neighbours. Choose how the dye goes on and see which
              keeps the picture sharp.
            </p>
          </div>

          <div className="dr-desk">
            <section className="dr-stage-card" aria-label="Side-by-side circular vs flatbed dye prediction">
              <div className="dr-stage-head">
                <span>
                  {sourceTag === "live"
                    ? "Calculated in your browser"
                    : sourceTag === "loading"
                      ? "Calculating…"
                      : sourceTag === "unavailable"
                        ? "Not calculated: see the message"
                        : "Worked example"}
                  {" · "}
                  <strong>{applicator === "dip" ? "Dip bath" : "Ink-jet drops"}</strong>
                </span>
                <span>stitch length off by {ppm} ppm</span>
              </div>

              <div className="dr-triptych">
                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>The picture</strong>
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
                    In an example cotton yarn.
                  </p>
                </article>

                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>Circular machine</strong>
                    <span>1× slip</span>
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
                      ? `Colour error ${isFiniteNumber(circ.delta_e00_p95) ? circ.delta_e00_p95.toFixed(1) : "—"} · sharp for ${isFiniteNumber(circ.coherent_horizon_circular_stitches) ? circ.coherent_horizon_circular_stitches : "—"} stitches`
                      : sourceTag === "unavailable" ? "No result" : "Calculating…"}
                  </p>
                </article>

                <article className="dr-panel">
                  <div className="dr-panel-head">
                    <strong>Flatbed machine</strong>
                    <span>2× slip</span>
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
                      ? `Colour error ${isFiniteNumber(flat.delta_e00_p95) ? flat.delta_e00_p95.toFixed(1) : "—"} · sharp for ${isFiniteNumber(flat.coherent_horizon_flatbed_stitches) ? flat.coherent_horizon_flatbed_stitches : "—"} stitches`
                      : sourceTag === "unavailable" ? "No result" : "Calculating…"}
                  </p>
                </article>
              </div>

              <dl className="dr-kpis" aria-live="polite">
                <div>
                  <dt>Stitches before it drifts, circular / flatbed</dt>
                  <dd>
                    {isFiniteNumber(circ?.coherent_horizon_circular_stitches) && isFiniteNumber(circ?.coherent_horizon_flatbed_stitches)
                      ? `${circ.coherent_horizon_circular_stitches} / ${circ.coherent_horizon_flatbed_stitches} st`
                      : "—"}
                    <small>This picture has 144</small>
                  </dd>
                </div>
                <div>
                  <dt>Worst slip on the flatbed</dt>
                  <dd>
                    {isFiniteNumber(flatShift) ? `±${flatShift.toFixed(2)} st` : "—"}
                    <small>{isFiniteNumber(flatTopoMult) ? `${flatTopoMult.toFixed(1)}×` : "—"} the circular machine</small>
                  </dd>
                </div>
                <div>
                  <dt>Detail lost as the dye spreads</dt>
                  <dd>
                    {isFiniteNumber(flat?.unreproducible_energy_fraction)
                      ? `${(flat.unreproducible_energy_fraction * 100).toFixed(1)}%`
                      : "—"}
                    <small>Dye spreads {wickMm.toFixed(1)} mm along the yarn</small>
                  </dd>
                </div>
                <div>
                  <dt>Colour the dyes cannot reach (ΔE)</dt>
                  <dd>
                    {isFiniteNumber(flat?.gamut_floor_delta_e00) ? flat.gamut_floor_delta_e00.toFixed(2) : "—"}
                    <small>The best these four dyes can do</small>
                  </dd>
                </div>
              </dl>
            </section>

            <aside className="dr-console" aria-label="Dye physics controls">
              <h2>Dye and yarn</h2>

              <label className="dr-field">
                Picture
                <select value={motif} onChange={(e) => setMotif(e.target.value as MotifId)}>
                  <option value="checker">Checkerboard</option>
                  <option value="botanical">Two-tone lattice</option>
                  <option value="horizon">Stripes</option>
                </select>
              </label>

              <div className="dr-field">
                <span>How the dye goes on</span>
                <div className="dr-seg" role="group" aria-label="Applicator type">
                  <button type="button" aria-pressed={applicator === "piezo"} onClick={() => setApplicator("piezo")}>
                    Ink-jet drops (0.8 mm)
                  </button>
                  <button type="button" aria-pressed={applicator === "dip"} onClick={() => setApplicator("dip")}>
                    Dip bath (12 mm)
                  </button>
                </div>
              </div>

              <div className="dr-field">
                <span>Error in the stitch length</span>
                <div className="dr-seg" role="group" aria-label="Systematic drift presets">
                  {DRIFT_PRESETS.map((v) => (
                    <button key={v} type="button" aria-pressed={ppm === v} onClick={() => setPpm(v)}>
                      {v} ppm
                    </button>
                  ))}
                </div>
              </div>

              <label className="dr-slider">
                <span>Fine adjustment</span>
                <output>{ppm} ppm ({(ppm * 1e-4).toFixed(3)}%)</output>
                <input type="range" min={0} max={3000} step={50} value={ppm} onChange={(e) => setPpm(Number(e.target.value))} />
              </label>

              <label className="dr-slider">
                <span>Random variation, stitch to stitch</span>
                <output>{sigmaEta.toFixed(3)}</output>
                <input type="range" min={0} max={0.025} step={0.0025} value={sigmaEta} onChange={(e) => setSigmaEta(Number(e.target.value))} />
              </label>

              {error && <p className="dr-error" role="alert">{error}</p>}
              <p className="dr-status-line">
                {sourceTag === "starter"
                  ? "Move any slider to calculate it again in your browser."
                  : sourceTag === "live"
                    ? "Calculated in your browser for these settings."
                    : sourceTag === "unavailable"
                      ? "No result for these settings; the message is above."
                    : "Calculating…"}
              </p>
            </aside>
          </div>

          <div className="dr-details-grid">
            <section aria-label="Five-regime Pareto frontier">
              <h2>Five ways to dye it, compared on a flatbed</h2>
              <p style={{ margin: "0 0 12px", fontSize: 13.5, lineHeight: 1.58, color: "#3d4a4e" }}>
                The colour error counts what each method does to the picture: slip, spreading dye, or too few colours. It
                leaves out the {isFiniteNumber(flat?.gamut_floor_delta_e00) ? flat.gamut_floor_delta_e00.toFixed(1) : "—"} that
                these dyes cannot reach with any method. Effort runs from 1, the simplest, to 5.
              </p>
              <div className="dr-table-wrap">
                <table className="dr-table">
                  <thead>
                    <tr>
                      <th>Method</th>
                      <th>Works here</th>
                      <th>Colour error (p95 ΔE00)</th>
                      <th>Effort</th>
                      <th>Why</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(flat?.pareto_regimes ?? []).map((row) => (
                      <tr key={row.regime}>
                        <td><strong>{REGIME_LABELS[row.regime] ?? row.regime}</strong></td>
                        <td>
                          <span className="dr-pill" data-ok={row.feasible}>
                            {row.feasible ? "Yes" : "No"}
                          </span>
                        </td>
                        <td className="num">{isFiniteNumber(row.expected_delta_e00_p95) ? row.expected_delta_e00_p95.toFixed(2) : "—"}</td>
                        <td className="num">{isFiniteNumber(row.complexity_rank) ? row.complexity_rank : "—"}</td>
                        <td title={row.rationale}>
                          {REGIME_WHY[row.regime]?.[0] ?? row.rationale}
                          {!row.feasible && ` ${REGIME_WHY[row.regime]?.[1] ?? row.refusal_reason ?? ""}`}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div style={{ marginTop: 18 }}>
                <CodeBlock title="Do the same on the command line" code={cliSnippet} />
              </div>
            </section>

            <aside className="dr-scope" aria-label="From plan to dye program">
              <h2>From plan to dye program</h2>
              <p>
                The same engine runs as <code>ftx dye</code>: print a calibration swatch, qualify it for bleed, wash
                (ISO 105-C06) and perspiration fastness (ISO 105-E04), and write the dye program for your dip baths
                or piezo heads.
              </p>
              <div className="dr-links">
                <a href={workbench("knit")}>Open the Knitting &amp; Dyeing workbench →</a>
                <a href="/experiments/multiscale-knit/">From yarn loop to pullover →</a>
              </div>
            </aside>
          </div>
        </div>
      </main>
      <SiteFooter />
    </>
  );
}
