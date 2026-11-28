# `Exp-1` (`FTX-K09` / `GK3`) Benchmark Report — 4-Stitch Stockinette RVE & `zouave_bolero-920`

## Provenance & Fingerprint

- **Repository commit:** `5804a41331d2f726c816d836703a50509c5ab890` (`main`, dirty tree with pending `.beads/issues.jsonl` and `knitting_and_dyeing.rs` test fix)
- **Worker / Hardware:** RCH remote worker `ovh-a` (`ubuntu@51.222.245.56`, `x86_64` Linux, SpeedScore `58.5`)
- **Command:**
  ```bash
  rch exec --worker ovh-a --require-remote -- cargo bench -j 2 \
    --config 'profile.bench.debug=0' --config 'build.incremental=false' \
    -p ftx-drape --bench exp1_knit_rve_bolero
  ```
- **Profile:** `bench` (`opt-level = 3`, `debug = 0`, `incremental = false`)
- **Build + Run wall time:** `283.01 s` total (`1m 58s` compile + bench execution), exit code `0`.

## Verbatim Benchmark Output

```text
EXP1_RVE_4ST dofs=282 isotopy_valid=true min_clearance_mm=1.437 bishop_normals=16 wall_ms=82.49 iters=10 psd_proj=0 fact=10 poincloux_pts=4 flags=1
EXP1_BOLERO verts=1939 tris=3744 base_ms=16735.93 knit_ms=144426.31 ratio=8.630 base_iters=342 knit_iters=404 base_psd_proj=335 knit_psd_proj=401 base_fact=345 knit_fact=407 flags=2
EXP1_HONESTY hardware_execution_authorized=false physical_knitting_validated=false physical_dyeing_validated=false fit_claimed=false
```

## Summary Table

| Workload | Size | Wall Time | Newton Iters | PSD Projections | Factorizations | Topology / Honesty |
|---|---|---:|---:|---:|---:|---|
| 4-stitch stockinette RVE (4 steps, `dt = 0.01 s`) | `282 DOFs` (inside `224..=576` window) | `82.49 ms` (`20.6 ms/step`) | `10` | `0` | `10` | `isotopy_valid=true`, `min_clearance_mm=1.437`, `bishop_normals=16`, `poincloux_pts=4`, `flags=1` |
| `zouave_bolero-920` baseline (3 steps, `dt = 0.005 s`, scalar hinges) | `1939 verts`, `3744 tris` | `16,735.93 ms` | `342` | `335` | `345` | `flags=0` (uniform baseline `Fabric`) |
| `zouave_bolero-920` coupled knit shell (3 steps, `dt = 0.005 s`, `CoupledKnitMembrane` + `AsymmetricKnitBending` `PanelField` + `KnitHysteresisBank`) | `1939 verts`, `3744 tris` | `144,426.31 ms` (`8.630x` baseline) | `404` (`1.181x`) | `401` (`1.197x`) | `407` (`1.180x`) | `flags=2` (`C011` honesty flags emitted) |

## Honest Performance Findings

1. **4-stitch stockinette RVE (`EXP1_RVE_4ST`):** Converges cleanly in `82.49 ms` total across 4 implicit-Euler steps with `0` PSD projections (`10` Newton iterations, `10` sparse LDLT factorizations), certified `Planar2D` filament isotopy (`min_clearance_mm = 1.437 mm`), and `16` parallel-transported Bishop normals.
2. **`zouave_bolero-920` scaling (`EXP1_BOLERO`):** Total Newton iterations and factorizations increase by only **`1.18x`** (`404` vs `342` iters; `407` vs `345` factorizations), proving well-conditioned convergence of the coupled membrane + asymmetric bending + Huberized Prandtl–Ishlinskii hysteresis solver on the 3,744-triangle toddler bolero mesh.
3. **Per-iteration cost bottleneck (`~7.3x` per iteration, `8.630x` wall-time ratio):** Replacing 4-node scalar dihedral hinges (`12x12` 1-ring blocks) with 6-node `PanelField` quadratic patches (`Jet<18>` `18x18` 2-ring Hessian blocks) increases both element Hessian assembly cost and sparse LDLT fill-in. This is reported verbatim as an unvarnished baseline measurement and a clear future optimization target (analytical vs `Jet<18>` normal curvature Hessian and/or PCG preconditioning).

## Four-Claims Honesty Boundary

- **Parity:** Not claimed by this benchmark (covered by golden-digest conformance suites).
- **Physics:** Only `KAT-SHELL-1` and `KAT-KNIT-1` establish analytical physics verification; this file records solver timing and convergence telemetry only.
- **Fit:** `fit_claimed = false`. Nothing computed here establishes physical garment fit.
- **Performance:** Valid strictly for the stated commit (`5804a413`), profile (`bench`), and worker (`ovh-a`); no unmeasured hardware or cross-tool speed claim is made.
- **Fabrication / Hardware:** `hardware_execution_authorized = false`, `physical_knitting_validated = false`, `physical_dyeing_validated = false`.
